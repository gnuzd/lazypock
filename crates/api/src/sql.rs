//! The Studio's SQL console: run free-form SQL, and describe the schema its
//! editor completes against.
//!
//! The console runs as the server's own role on purpose: it is the way out when
//! a rule or a migration left the database in a state the API cannot express.

use std::time::Instant;

use lazypock_core::{Error, Result};
use lazypock_db::error::PgExt;
use lazypock_db::pool::Db;
use tokio_postgres::SimpleQueryMessage;

/// How many rows one statement may return to the editor before the reply says
/// the rest was cut. Big enough to see a problem, small enough not to stall the
/// console on a whole table.
pub const MAX_ROWS: usize = 1000;

/// One column of a table, for completion.
pub struct Column {
    pub name: String,
    pub ty: String,
}

pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
}

/// One statement's result. A statement that returns no rows (`create table`,
/// `insert`) has no columns and only `affected`.
pub struct ResultSet {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub affected: u64,
    pub truncated: bool,
}

pub struct Outcome {
    pub results: Vec<ResultSet>,
    pub duration_ms: f64,
}

/// Run every statement in `statement`, in order, and collect what each returned.
///
/// The simple-query protocol is used because a console has no parameters to
/// bind: every value comes back as text (or NULL), whatever the column's type,
/// which is what the grid wants.
pub async fn run(db: &Db, statement: &str) -> Result<Outcome> {
    if statement.trim().is_empty() {
        return Err(Error::Validation("there is no statement to run".into()));
    }
    let conn = db.conn().await?;
    let started = Instant::now();
    let messages = conn.simple_query(statement).await.map_err(query_error)?;
    let duration_ms = started.elapsed().as_secs_f64() * 1000.0;

    let mut results: Vec<ResultSet> = Vec::new();
    // Whether the last result is still waiting for its `CommandComplete`; one
    // without a `RowDescription` is that command's own result.
    let mut open = false;
    for message in messages {
        match message {
            SimpleQueryMessage::RowDescription(columns) => {
                results.push(ResultSet {
                    columns: columns.iter().map(|c| c.name().to_string()).collect(),
                    rows: Vec::new(),
                    affected: 0,
                    truncated: false,
                });
                open = true;
            }
            SimpleQueryMessage::Row(row) => {
                let Some(result) = results.last_mut() else {
                    continue;
                };
                if result.rows.len() >= MAX_ROWS {
                    result.truncated = true;
                    continue;
                }
                result.rows.push(
                    (0..row.len())
                        .map(|i| row.get(i).map(str::to_string))
                        .collect(),
                );
            }
            SimpleQueryMessage::CommandComplete(affected) => match results.last_mut() {
                Some(result) if open => {
                    result.affected = affected;
                    open = false;
                }
                _ => results.push(ResultSet {
                    columns: Vec::new(),
                    rows: Vec::new(),
                    affected,
                    truncated: false,
                }),
            },
            _ => {}
        }
    }

    Ok(Outcome {
        results,
        duration_ms,
    })
}

/// The database's own words. `tokio_postgres`'s `Display` is just "db error",
/// which tells a console user nothing.
fn query_error(e: tokio_postgres::Error) -> Error {
    let Some(db) = e.as_db_error() else {
        return Error::Database(e.to_string());
    };
    let mut text = db.message().to_string();
    if let Some(detail) = db.detail() {
        text.push_str(" — ");
        text.push_str(detail);
    }
    if let Some(hint) = db.hint() {
        text.push_str(" (hint: ");
        text.push_str(hint);
        text.push(')');
    }
    Error::Database(text)
}

/// Every table and column in `public`, in name order, for the editor's
/// completion. The collection tables and the server's own `_` tables are here
/// alike: a console may need either.
pub async fn schema(db: &Db) -> Result<Vec<Table>> {
    let conn = db.conn().await?;
    let rows = conn
        .query_typed(
            "select c.table_name, c.column_name, c.data_type \
             from information_schema.columns c \
             join information_schema.tables t \
               on t.table_schema = c.table_schema and t.table_name = c.table_name \
             where c.table_schema = 'public' and t.table_type = 'BASE TABLE' \
             order by c.table_name, c.ordinal_position",
            &[],
        )
        .await
        .pg()?;

    let mut tables: Vec<Table> = Vec::new();
    for row in rows {
        let name: String = row.get(0);
        if tables.last().map(|t| t.name.as_str()) != Some(name.as_str()) {
            tables.push(Table {
                name: name.clone(),
                columns: Vec::new(),
            });
        }
        if let Some(table) = tables.last_mut() {
            table.columns.push(Column {
                name: row.get(1),
                ty: row.get(2),
            });
        }
    }
    Ok(tables)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_empty_statement_is_refused_before_a_connection_is_taken() {
        // The database is not reached: validation happens first, so a blank
        // console line is never a query.
        let db = Db::connect("postgresql://127.0.0.1:1/none", &Default::default())
            .await
            .expect("building a pool does not connect");
        let e = run(&db, "  \n\t ")
            .await
            .err()
            .expect("a blank statement is refused");
        assert!(e.to_string().contains("no statement"), "{e}");
    }
}
