//! `-created,title` → ORDER BY, with every field checked against the schema.

use crate::error::{self};
use crate::schema::{Collection, MASKED_EMAIL_SQL, Schema};
use crate::types::Kind;
use sea_query::{Alias, Expr, Order, SimpleExpr};

use lazypock_core::Result;

const MAX_KEYS: usize = 4;

/// Returns `(column, direction)` pairs. Always ends with `id` so pagination is
/// stable when the requested keys tie.
/// One ORDER BY key.
pub struct SortKey {
    pub column: String,
    pub expr: SimpleExpr,
    pub order: Order,
}

fn key(c: &Collection, name: &str, order: Order) -> SortKey {
    // An auth collection's email sorts by what the caller can see, so sorting cannot reveal it.
    let expr: SimpleExpr = if c.ty.is_auth() && name == "email" {
        Expr::cust(MASKED_EMAIL_SQL)
    } else {
        Expr::col(Alias::new(name)).into()
    };
    SortKey {
        column: name.to_string(),
        expr,
        order,
    }
}

pub fn parse(c: &Collection, spec: Option<&str>) -> Result<Vec<SortKey>> {
    parse_in(c, spec, None)
}

/// [`parse`] with the schema, so a key may name a related record's field
/// (`-user.email`). Rules do not sort; API reads pass the schema.
pub fn parse_in(
    c: &Collection,
    spec: Option<&str>,
    schema: Option<&Schema>,
) -> Result<Vec<SortKey>> {
    let bad = |m: String| error::invalid_sort(m);
    let mut out: Vec<SortKey> = Vec::new();
    let mut has_id = false;

    for raw in spec
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if out.len() >= MAX_KEYS {
            return Err(bad(format!("at most {MAX_KEYS} sort keys")));
        }
        let (name, order) = match raw.strip_prefix('-') {
            Some(n) => (n, Order::Desc),
            None => (raw.strip_prefix('+').unwrap_or(raw), Order::Asc),
        };
        if name.contains('.') {
            let Some(schema) = schema else {
                return Err(bad(format!("nested field {name:?} is not supported here")));
            };
            out.push(nested_key(c, schema, name, order).map_err(bad)?);
            continue;
        }
        match c.column_kind(name) {
            None => return Err(bad(format!("unknown field {name:?}"))),
            Some(Kind::Json) => return Err(bad(format!("cannot sort by json field {name:?}"))),
            Some(_) => {}
        }
        has_id |= name == "id";
        out.push(key(c, name, order));
    }
    if !has_id {
        out.push(key(c, "id", Order::Asc));
    }
    Ok(out)
}

/// `user.email` sorts by that field of the first related record (lowest id), so a
/// multiple relation still has one value to order by.
fn nested_key(
    c: &Collection,
    schema: &Schema,
    name: &str,
    order: Order,
) -> std::result::Result<SortKey, String> {
    let (steps, column) = c.relation_path(schema, name)?;
    let leaf = c.path_leaf(&steps);
    match leaf.column_kind(&column) {
        None => return Err(format!("unknown field {name:?}")),
        Some(Kind::Json) => return Err(format!("cannot sort by json field {name:?}")),
        Some(_) => {}
    }
    let mut from: Vec<String> = Vec::new();
    let mut joins: Vec<String> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let alias = format!("_x{}", i + 1);
        let parent = if i == 0 {
            c.name.quoted()
        } else {
            format!("\"_x{i}\"")
        };
        let field = step.field.quoted();
        joins.push(if step.multiple {
            format!("{alias}.\"id\" = any({parent}.{field})")
        } else {
            format!("{alias}.\"id\" = {parent}.{field}")
        });
        from.push(format!("{} {alias}", step.target.name.quoted()));
    }
    // Deeper paths join several tables, and the masked-email expression names its
    // columns unqualified; that resolves only while one of them has them.
    let alias = format!("_x{}", steps.len());
    let picked = if leaf.ty.is_auth() && column == "email" {
        MASKED_EMAIL_SQL.to_string()
    } else {
        format!("{alias}.\"{column}\"")
    };
    from.reverse();
    Ok(SortKey {
        column: name.to_string(),
        expr: Expr::cust(format!(
            "(select {picked} from {} where {} order by {alias}.\"id\" limit 1)",
            from.join(", "),
            joins.join(" and ")
        )),
        order,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Field;
    use crate::types::{CollectionType, FieldType};
    use sea_query::{PostgresQueryBuilder, Query};

    fn coll() -> Collection {
        let mut c = Collection::new("posts", CollectionType::Base).unwrap();
        c.fields = vec![
            Field::new("title", FieldType::Text).unwrap(),
            Field::new("meta", FieldType::Json).unwrap(),
        ];
        c
    }

    fn names(v: &[SortKey]) -> Vec<String> {
        v.iter()
            .map(|k| {
                format!(
                    "{}{}",
                    if matches!(k.order, Order::Desc) {
                        "-"
                    } else {
                        ""
                    },
                    k.column
                )
            })
            .collect()
    }

    #[test]
    fn parses_directions_and_appends_id() {
        assert_eq!(
            names(&parse(&coll(), Some("-created, title")).unwrap()),
            ["-created", "title", "id"]
        );
        assert_eq!(names(&parse(&coll(), None).unwrap()), ["id"]);
        assert_eq!(names(&parse(&coll(), Some("-id")).unwrap()), ["-id"]);
    }

    #[test]
    fn rejects_unknown_json_and_too_many() {
        assert!(parse(&coll(), Some("nope")).is_err());
        assert!(parse(&coll(), Some("meta")).is_err());
        assert!(parse(&coll(), Some("title; DROP TABLE x")).is_err());
        assert!(parse(&coll(), Some("id,id,id,id,id")).is_err());
    }

    #[test]
    fn a_dotted_key_sorts_by_the_related_value() {
        let mut users = Collection::new("users", CollectionType::Base).unwrap();
        users.fields = vec![Field::new("name", FieldType::Text).unwrap()];
        let mut posts = coll();
        let mut user = Field::new("user", FieldType::Relation).unwrap();
        user.options = serde_json::json!({"collectionName": "users"});
        posts.fields.push(user);
        let schema = crate::schema::Schema::of(vec![posts, users]);
        let posts = schema.get("posts").unwrap();

        let k = parse_in(posts, Some("-user.name"), Some(&schema)).unwrap();
        let sql = Query::select()
            .expr(k[0].expr.clone())
            .to_string(PostgresQueryBuilder);
        assert!(
            sql.contains(r#"(select _x1."name" from "users" _x1 where _x1."id" = "posts"."user" order by _x1."id" limit 1)"#),
            "{sql}"
        );
        assert!(matches!(k[0].order, Order::Desc));
        assert!(parse_in(posts, Some("user.name"), None).is_err());
    }

    #[test]
    fn an_auth_collections_email_sorts_by_the_masked_value() {
        let mut auth = Collection::new("users", CollectionType::Auth).unwrap();
        auth.fields = crate::schema::auth_system_fields();
        let k = parse(&auth, Some("email")).unwrap();
        let sql = Query::select()
            .expr(k[0].expr.clone())
            .to_string(PostgresQueryBuilder);
        assert!(sql.contains("emailVisibility"), "{sql}");
        let sql = Query::select()
            .expr(parse(&coll(), Some("title")).unwrap()[0].expr.clone())
            .to_string(PostgresQueryBuilder);
        assert_eq!(sql, "SELECT \"title\"");
    }
}
