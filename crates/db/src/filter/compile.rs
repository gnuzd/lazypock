//! AST → SQL, checked against the collection's schema.
//!
//! One compiler, two output modes:
//! - `Mode::Bind`: values become `$n` parameters (API reads).
//! - `Mode::Inline`: values are rendered as escaped literals (RLS policies;
//!   `CREATE POLICY` is DDL and cannot take parameters). Literals only ever come
//!   from the parsed AST, and strings go through `pg_string_literal`.
//!
//! Field names are never trusted: every one must exist in the collection.

use super::{AuthRef, Expr, Lit, Macro, Op, Operand};
use crate::error::{self};
use crate::schema::{Collection, MASKED_EMAIL_SQL, RelationStep, Schema};
use crate::types::Kind;
use lazypock_core::Error;
use sea_query::{Alias, BinOper, Expr as E, ExprTrait, PostgresQueryBuilder, Query, SimpleExpr};

use lazypock_core::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Bind,
    Inline,
}

fn err(msg: impl Into<String>) -> Error {
    error::invalid_filter(msg.into())
}

/// One step of a `relation.column` path: a relation field and the collection its ids
/// point at.
type Step = RelationStep;

/// What one side of a comparison is, once resolved against the schema.
enum Side {
    /// (name, kind, masked): `masked` = an auth collection's `email` in a client-facing
    /// filter, compared through `MASKED_EMAIL_SQL` instead of the raw column.
    Col(String, Kind, bool),
    /// `relation.column`: compared inside an `exists` over the related records, so the
    /// target collection's own rules decide which of them count.
    Nested {
        steps: Vec<Step>,
        column: String,
        kind: Kind,
        masked: bool,
    },
    Auth(AuthRef),
    Now,
    Lit(Lit),
}

/// How deep a dotted path may go (`a.b.c.d`).
pub fn compile(c: &Collection, e: &Expr, mode: Mode) -> Result<SimpleExpr> {
    walk(c, e, mode, None)
}

/// [`compile`] with the schema at hand, so a filter may compare a related record's
/// own field (`user.email`). API reads pass it; rules cannot, as a rule is compiled
/// against its collection alone.
pub fn compile_in(c: &Collection, e: &Expr, schema: &Schema, mode: Mode) -> Result<SimpleExpr> {
    walk(c, e, mode, Some(schema))
}

fn walk(c: &Collection, e: &Expr, mode: Mode, schema: Option<&Schema>) -> Result<SimpleExpr> {
    match e {
        Expr::And(parts) => fold(c, parts, mode, schema, SimpleExpr::and),
        Expr::Or(parts) => fold(c, parts, mode, schema, SimpleExpr::or),
        Expr::Cmp(l, op, r) => compare(c, l, *op, r, mode, schema),
    }
}

fn fold(
    c: &Collection,
    parts: &[Expr],
    mode: Mode,
    schema: Option<&Schema>,
    join: fn(SimpleExpr, SimpleExpr) -> SimpleExpr,
) -> Result<SimpleExpr> {
    let mut it = parts.iter();
    let first = it.next().ok_or_else(|| err("empty group"))?;
    let mut acc = walk(c, first, mode, schema)?;
    for p in it {
        acc = join(acc, walk(c, p, mode, schema)?);
    }
    Ok(acc)
}

fn resolve(c: &Collection, o: &Operand, mode: Mode, schema: Option<&Schema>) -> Result<Side> {
    Ok(match o {
        Operand::Field(name) => match name.split_once('.') {
            Some(_) => resolve_nested(c, name, mode, schema)?,
            None => {
                let ty = c
                    .column_kind(name)
                    .ok_or_else(|| err(format!("unknown field {name:?}")))?;
                Side::Col(
                    name.clone(),
                    ty,
                    mode == Mode::Bind && c.ty.is_auth() && name == "email",
                )
            }
        },
        Operand::Macro(Macro::Auth(r)) => Side::Auth(r.clone()),
        Operand::Macro(Macro::Now) => Side::Now,
        Operand::Lit(l) => Side::Lit(l.clone()),
    })
}

/// `user.email` (or deeper) → the chain of relations down to a column of the last one.
fn resolve_nested(c: &Collection, name: &str, mode: Mode, schema: Option<&Schema>) -> Result<Side> {
    // A policy has no schema to resolve against, and must not read a related table.
    let Some(schema) = schema.filter(|_| mode == Mode::Bind) else {
        return Err(err(format!("nested field {name:?} is not supported here")));
    };
    let (steps, column) = c.relation_path(schema, name).map_err(err)?;
    let leaf = c.path_leaf(&steps);
    let kind = leaf
        .column_kind(&column)
        .ok_or_else(|| err(format!("unknown field {name:?}")))?;
    Ok(Side::Nested {
        masked: leaf.ty.is_auth() && column == "email",
        steps,
        column,
        kind,
    })
}

fn side_type(s: &Side) -> Option<Kind> {
    match s {
        Side::Col(_, t, _) | Side::Nested { kind: t, .. } => Some(*t),
        Side::Auth(_) => Some(Kind::Text),
        Side::Now => Some(Kind::Date),
        Side::Lit(_) => None,
    }
}

fn compare(
    c: &Collection,
    l: &Operand,
    op: Op,
    r: &Operand,
    mode: Mode,
    schema: Option<&Schema>,
) -> Result<SimpleExpr> {
    let (ls, rs) = (resolve(c, l, mode, schema)?, resolve(c, r, mode, schema)?);
    // A plain column of the queried table must be qualified when it appears inside a
    // nested `exists`, or the related table could shadow it.
    let qualified = matches!(ls, Side::Nested { .. }) || matches!(rs, Side::Nested { .. });

    // `x = null` / `x != null`
    match (&ls, &rs) {
        (Side::Lit(Lit::Null), Side::Lit(_)) | (Side::Lit(_), Side::Lit(Lit::Null)) => {
            return Err(err("a comparison needs a field"));
        }
        (Side::Lit(Lit::Null), other) | (other, Side::Lit(Lit::Null)) => {
            let e = operand_sql(c, other, None, mode, qualified)?;
            return match op {
                Op::Eq => Ok(wrap_nested(c, other, e.is_null())),
                Op::Ne => Ok(wrap_nested(c, other, e.is_not_null())),
                _ => Err(err("null can only be used with = and !=")),
            };
        }
        _ => {}
    }

    if matches!(ls, Side::Lit(_)) && matches!(rs, Side::Lit(_)) {
        return Err(err("a comparison needs a field"));
    }
    if matches!(ls, Side::Lit(_)) && matches!(op, Op::Like | Op::NotLike) {
        return Err(err("the left side of ~ must be a field"));
    }

    // The side with a known type decides how a literal on the other side is read.
    let (lt, rt) = (side_type(&ls), side_type(&rs));
    let target = lt.or(rt);
    if let (Some(a), Some(b)) = (lt, rt) {
        let numeric = |t| matches!(t, Kind::Int | Kind::Number);
        if a != b && !(numeric(a) && numeric(b)) {
            return Err(err("cannot compare fields of different types"));
        }
    }
    let ty = target.ok_or_else(|| err("a comparison needs a field"))?;

    match (ty, op) {
        (Kind::Json, _) => return Err(err("json fields can only be compared with null")),
        (Kind::Bool, o) if !matches!(o, Op::Eq | Op::Ne) => {
            return Err(err("bool fields only support = and !="));
        }
        (t, Op::Like | Op::NotLike) if t != Kind::Text => {
            return Err(err("~ and !~ only work on text fields"));
        }
        _ => {}
    }

    let left = operand_sql(c, &ls, Some(ty), mode, qualified)?;
    let right = if matches!(op, Op::Like | Op::NotLike) {
        let Side::Lit(Lit::Str(s)) = &rs else {
            return Err(err("the right side of ~ must be a quoted string"));
        };
        text_value(&like_pattern(s), mode)?
    } else {
        operand_sql(c, &rs, Some(ty), mode, qualified)?
    };

    let cmp = match op {
        Op::Eq => left.eq(right),
        Op::Ne => left.ne(right),
        Op::Gt => left.gt(right),
        Op::Ge => left.gte(right),
        Op::Lt => left.lt(right),
        Op::Le => left.lte(right),
        Op::Like => left.binary(BinOper::Custom("ILIKE"), right),
        Op::NotLike => left.binary(BinOper::Custom("NOT ILIKE"), right),
    };

    // Two nested sides share one `exists`, so they must name the same relation.
    if let (Side::Nested { steps: a, .. }, Side::Nested { steps: b, .. }) = (&ls, &rs) {
        if a.len() != b.len() || a.iter().zip(b).any(|(x, y)| x.field != y.field) {
            return Err(err("cannot compare fields of two different relations"));
        }
    }
    Ok(match (&ls, &rs) {
        (Side::Nested { .. }, Side::Nested { .. }) => wrap_nested(c, &ls, cmp),
        _ => wrap_nested(c, &ls, wrap_nested(c, &rs, cmp)),
    })
}

/// `"name"`: safe because a name is checked against the schema before any SQL.
fn quoted(name: &str) -> String {
    format!("\"{name}\"")
}

/// The SQL for one side. `qualified` names the queried table, for a plain column used
/// inside a nested subquery.
fn operand_sql(
    c: &Collection,
    s: &Side,
    ty: Option<Kind>,
    mode: Mode,
    qualified: bool,
) -> Result<SimpleExpr> {
    match s {
        Side::Col(_, _, true) => Ok(E::cust(MASKED_EMAIL_SQL)),
        Side::Col(name, _, false) if qualified => {
            Ok(E::cust(format!("{}.{}", c.name.quoted(), quoted(name))))
        }
        Side::Col(name, _, false) => Ok(E::col(Alias::new(name.clone())).into()),
        Side::Nested {
            steps,
            column,
            masked,
            ..
        } => {
            // Unqualified masked-email columns resolve to the innermost `from`.
            Ok(if *masked {
                E::cust(MASKED_EMAIL_SQL)
            } else {
                E::cust(format!("_x{}.{}", steps.len(), quoted(column)))
            })
        }
        _ => value(s, ty, mode),
    }
}

/// Wrap `inner` in one `exists` per step, innermost first: each related record replaces
/// the step above it, so only records the caller may read can satisfy the filter.
fn wrap_nested(c: &Collection, s: &Side, inner: SimpleExpr) -> SimpleExpr {
    let Side::Nested { steps, .. } = s else {
        return inner;
    };
    let mut expr = inner;
    for i in (0..steps.len()).rev() {
        let alias = format!("_x{}", i + 1);
        let parent = if i == 0 {
            c.name.quoted()
        } else {
            format!("\"_x{i}\"")
        };
        let field = steps[i].field.quoted();
        let join = if steps[i].multiple {
            format!("{alias}.\"id\" = any({parent}.{field})")
        } else {
            format!("{alias}.\"id\" = {parent}.{field}")
        };
        let mut q = Query::select();
        q.expr(E::cust("1"))
            .from_as(Alias::new(steps[i].target.name.as_str()), Alias::new(alias))
            .and_where(E::cust(join))
            .and_where(expr);
        expr = E::exists(q);
    }
    expr
}

/// `~` semantics: with no `%` the pattern is wrapped (`%x%`); `_` and `\` are
/// always literal.
fn like_pattern(s: &str) -> String {
    let has_wildcard = s.contains('%');
    let mut out = String::with_capacity(s.len() + 2);
    if !has_wildcard {
        out.push('%');
    }
    for ch in s.chars() {
        if matches!(ch, '\\' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    if !has_wildcard {
        out.push('%');
    }
    out
}

fn value(s: &Side, ty: Option<Kind>, mode: Mode) -> Result<SimpleExpr> {
    match s {
        Side::Col(_, _, true) => Ok(E::cust(MASKED_EMAIL_SQL)),
        Side::Col(name, _, false) => Ok(E::col(Alias::new(name.clone())).into()),
        // `operand_sql` renders a nested path; it never reaches here alone.
        Side::Nested { .. } => Err(err("a comparison needs a field")),
        Side::Auth(r) => Ok(E::cust(auth_sql(r))),
        Side::Now => Ok(E::cust("now()")),
        Side::Lit(l) => literal(
            l,
            ty.ok_or_else(|| err("a comparison needs a field"))?,
            mode,
        ),
    }
}

/// The SQL for `@request.auth.*`. The claim name is an identifier by grammar, so
/// quoting it as a string literal needs no escaping.
fn auth_sql(r: &AuthRef) -> String {
    match r {
        AuthRef::Id => "auth.uid()::text".into(),
        AuthRef::Email => "auth.claim('email')".into(),
        AuthRef::CollectionId => "auth.collection_id()::text".into(),
        AuthRef::CollectionName => "auth.collection_name()::text".into(),
        AuthRef::Claim(name) => format!("auth.claim('{name}')"),
    }
}

fn text_value(s: &str, mode: Mode) -> Result<SimpleExpr> {
    Ok(match mode {
        Mode::Bind => E::val(s.to_owned()).into(),
        Mode::Inline => E::cust(pg_string_literal(s)?),
    })
}

fn literal(l: &Lit, ty: Kind, mode: Mode) -> Result<SimpleExpr> {
    let mismatch = || err(format!("value does not fit a {} field", ty.name()));
    Ok(match (ty, l, mode) {
        (Kind::Text, Lit::Str(s), m) => text_value(s, m)?,
        (Kind::Int, Lit::Int(i), Mode::Bind) => E::val(*i).into(),
        (Kind::Int, Lit::Int(i), Mode::Inline) => E::cust(i.to_string()),
        (Kind::Number, Lit::Int(i), Mode::Bind) => E::val(*i as f64).into(),
        (Kind::Number, Lit::Num(f), Mode::Bind) => E::val(*f).into(),
        (Kind::Number, Lit::Int(i), Mode::Inline) => E::cust(format!("{i}::float8")),
        (Kind::Number, Lit::Num(f), Mode::Inline) if f.is_finite() => {
            E::cust(format!("{f:?}::float8"))
        }
        (Kind::Bool, Lit::Bool(b), Mode::Bind) => E::val(*b).into(),
        (Kind::Bool, Lit::Bool(b), Mode::Inline) => E::cust(if *b { "true" } else { "false" }),
        (Kind::Date, Lit::Str(s), Mode::Bind) => {
            E::val(s.clone()).cast_as(Alias::new("timestamptz"))
        }
        (Kind::Date, Lit::Str(s), Mode::Inline) => {
            E::cust(format!("CAST({} AS timestamptz)", pg_string_literal(s)?))
        }
        _ => return Err(mismatch()),
    })
}

/// `E'…'` with `\` and `'` doubled: correct whatever `standard_conforming_strings` says.
pub(crate) fn pg_string_literal(s: &str) -> Result<String> {
    if s.contains('\0') {
        return Err(err("NUL characters are not allowed"));
    }
    let mut out = String::with_capacity(s.len() + 3);
    out.push_str("E'");
    for ch in s.chars() {
        match ch {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('\'');
    Ok(out)
}

/// Render an inline-mode expression as SQL text (for `CREATE POLICY`).
pub fn render_inline(e: SimpleExpr) -> String {
    let sql = Query::select().expr(e).to_string(PostgresQueryBuilder);
    sql.strip_prefix("SELECT ").unwrap_or(&sql).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::parse;
    use crate::schema::Field;
    use crate::types::{CollectionType, FieldType};
    use serde_json::json;

    fn coll() -> Collection {
        let mut c = Collection::new("posts", CollectionType::Base).unwrap();
        let mut views = Field::new("views", FieldType::Number).unwrap();
        views.options = json!({"onlyInt": true});
        c.fields = vec![
            Field::new("title", FieldType::Text).unwrap(),
            views,
            Field::new("score", FieldType::Number).unwrap(),
            Field::new("featured", FieldType::Bool).unwrap(),
            Field::new("meta", FieldType::Json).unwrap(),
            Field::new("owner", FieldType::Text).unwrap(),
            Field::new("firstName", FieldType::Text).unwrap(),
        ];
        c
    }

    fn inline(src: &str) -> Result<String> {
        compile(&coll(), &parse(src)?, Mode::Inline).map(render_inline)
    }

    fn bound(src: &str) -> Result<(String, usize)> {
        let e = compile(&coll(), &parse(src)?, Mode::Bind)?;
        let (sql, values) = Query::select().expr(e).build(PostgresQueryBuilder);
        Ok((sql.trim_start_matches("SELECT ").to_owned(), values.0.len()))
    }

    /// `posts.user` → `users`, `users.profile` → `profiles`, `posts.tags` a list.
    fn nested_schema() -> Schema {
        let mut posts = coll();
        let mut users = Collection::new("users", CollectionType::Base).unwrap();
        let mut profiles = Collection::new("profiles", CollectionType::Base).unwrap();
        profiles.fields = vec![Field::new("city", FieldType::Text).unwrap()];
        let mut profile = Field::new("profile", FieldType::Relation).unwrap();
        profile.options = json!({"collectionName": "profiles"});
        users.fields = vec![Field::new("name", FieldType::Text).unwrap(), profile];
        let mut user = Field::new("user", FieldType::Relation).unwrap();
        user.options = json!({"collectionName": "users"});
        let mut tags = Field::new("tags", FieldType::Relation).unwrap();
        tags.options = json!({"collectionName": "users", "maxSelect": 3});
        posts.fields.push(user);
        posts.fields.push(tags);
        Schema::of(vec![posts, users, profiles])
    }

    fn nested_sql(src: &str) -> String {
        let s = nested_schema();
        let c = s.get("posts").unwrap();
        let e = compile_in(c, &parse(src).unwrap(), &s, Mode::Bind).unwrap();
        Query::select().expr(e).build(PostgresQueryBuilder).0
    }

    #[test]
    fn a_dotted_field_reads_the_related_record() {
        let sql = nested_sql("user.name = 'ann'");
        assert!(sql.contains(r#"EXISTS"#), "{sql}");
        assert!(sql.contains(r#"FROM "users" AS "_x1""#), "{sql}");
        assert!(sql.contains(r#"_x1."id" = "posts"."user""#), "{sql}");
        assert!(sql.contains(r#"_x1."name""#), "{sql}");

        // Two relations deep, and a list of ids.
        let sql = nested_sql("user.profile.city = 'x'");
        assert!(sql.contains(r#"FROM "profiles" AS "_x2""#), "{sql}");
        assert!(sql.contains(r#"_x2."id" = "_x1"."profile""#), "{sql}");
        let sql = nested_sql("tags.name = 'x'");
        assert!(sql.contains(r#"_x1."id" = any("posts"."tags")"#), "{sql}");
    }

    #[test]
    fn a_dotted_field_is_rejected_without_the_schema() {
        let e = parse("user.name = 'x'").unwrap();
        let err = compile(&coll(), &e, Mode::Bind).unwrap_err().to_string();
        assert!(err.contains("nested field"), "{err}");
    }

    #[test]
    fn inline_renders_expected_sql() {
        assert_eq!(inline("views > 10").unwrap(), "\"views\" > (10)");
        assert_eq!(inline("featured = true").unwrap(), "\"featured\" = (true)");
        assert_eq!(inline("meta = null").unwrap(), "\"meta\" IS NULL");
        assert_eq!(inline("firstName = 'a'").unwrap(), "\"firstName\" = (E'a')");
    }

    #[test]
    fn auth_macros_use_the_auth_helpers() {
        assert_eq!(
            inline("owner = @request.auth.id").unwrap(),
            "\"owner\" = (auth.uid()::text)"
        );
        assert_eq!(
            inline("@request.auth.id != ''").unwrap(),
            "(auth.uid()::text) <> (E'')"
        );
        assert_eq!(
            inline("title = @request.auth.email").unwrap(),
            "\"title\" = (auth.claim('email'))"
        );
        assert_eq!(
            inline("title = @request.auth.role").unwrap(),
            "\"title\" = (auth.claim('role'))"
        );
        assert_eq!(
            inline("owner = @request.auth.collectionId").unwrap(),
            "\"owner\" = (auth.collection_id()::text)"
        );
        assert_eq!(
            inline("@request.auth.role = 'admin'").unwrap(),
            "(auth.claim('role')) = (E'admin')"
        );
    }

    #[test]
    fn bind_mode_uses_parameters_not_text() {
        let (sql, n) = bound("title = 'x' && views > 3").unwrap();
        assert_eq!(n, 2);
        assert!(!sql.contains("'x'"));
        assert!(sql.contains("$1") && sql.contains("$2"));
    }

    #[test]
    fn like_wraps_and_escapes() {
        assert_eq!(like_pattern("ab"), "%ab%");
        assert_eq!(like_pattern("a_b"), "%a\\_b%");
        assert_eq!(like_pattern("ab%"), "ab%");
        assert_eq!(like_pattern("a\\b"), "%a\\\\b%");
    }

    #[test]
    fn precedence_is_parenthesised() {
        let sql = inline("(views > 1 || views < 0) && featured = true").unwrap();
        assert!(sql.starts_with('('), "{sql}");
    }

    #[test]
    fn unknown_hidden_and_mismatched_are_rejected() {
        for bad in [
            "nope = 1",
            "views = 'a'",
            "title = 1",
            "featured > true",
            "meta = 'x'",
            "views ~ 'a'",
            "1 = 1",
            "'a' = 'b'",
            "title = views",
            "views = null && 1 > 2",
            "@request.auth.id = 1",
            "views = @request.auth.id",
        ] {
            assert!(inline(bad).is_err(), "{bad:?} should fail");
        }
        assert!(inline("views < score").is_ok());

        let mut auth = Collection::new("users", CollectionType::Auth).unwrap();
        auth.fields = crate::schema::auth_system_fields();
        let e = |s: &str| compile(&auth, &parse(s).unwrap(), Mode::Inline);
        assert!(e("email = 'a'").is_ok());
        assert!(
            e("password_hash = 'x'").is_err(),
            "credentials are not filterable"
        );
        assert!(e("token_key = 'x'").is_err());
    }

    #[test]
    fn email_is_masked_in_client_filters_but_not_in_rules() {
        let mut auth = Collection::new("users", CollectionType::Auth).unwrap();
        auth.fields = crate::schema::auth_system_fields();
        let ast = parse("email = 'a@b.co'").unwrap();
        let client = render_inline(compile(&auth, &ast, Mode::Bind).unwrap());
        assert!(
            client.contains("emailVisibility") && client.contains("current_user"),
            "{client}"
        );
        let rule = render_inline(compile(&auth, &ast, Mode::Inline).unwrap());
        assert_eq!(
            rule, "\"email\" = (E'a@b.co')",
            "RLS rules compare the real column"
        );
        // a base collection that happens to have a field named email is not special
        let mut base = Collection::new("contacts", CollectionType::Base).unwrap();
        base.fields = vec![Field::new("email", FieldType::Email).unwrap()];
        let plain = render_inline(compile(&base, &ast, Mode::Bind).unwrap());
        assert!(!plain.contains("emailVisibility"), "{plain}");
    }

    // The RLS path inlines literals, so these are the tests that matter most.
    #[test]
    fn quotes_cannot_break_out_of_a_literal() {
        let sql = inline(r#"title = 'a\' OR true --'"#).unwrap();
        assert_eq!(sql, r#""title" = (E'a'' OR true --')"#);
        let sql = inline(r#"title = "it's""#).unwrap();
        assert_eq!(sql, r#""title" = (E'it''s')"#);
        let sql = inline(r#"title = 'back\\slash'"#).unwrap();
        assert_eq!(sql, r#""title" = (E'back\\slash')"#);
    }

    #[test]
    fn nul_bytes_are_rejected() {
        assert!(pg_string_literal("a\0b").is_err());
    }

    #[test]
    fn dates_are_cast() {
        assert_eq!(
            inline("created < '2026-01-01'").unwrap(),
            "\"created\" < (CAST(E'2026-01-01' AS timestamptz))"
        );
        assert_eq!(inline("created < @now").unwrap(), "\"created\" < (now())");
    }
}
