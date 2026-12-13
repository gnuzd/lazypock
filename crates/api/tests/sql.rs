//! Live test for the studio's SQL console: statements run in order, rows come
//! back as text (NULL as NULL), a big result is cut, and the schema names the
//! table it just made.
//!
//! ```sh
//! docker run -d --name lazypock-test-db -p 55432:5432 \
//!   -e POSTGRES_PASSWORD=postgres -e POSTGRES_DB=lazypock_test postgres:16-alpine
//! cargo test -p lazypock-api --test sql
//! ```
//!
//! Without a reachable database the test reports and passes.

use lazypock_api::sql::{MAX_ROWS, run, schema};
use lazypock_db::pool::{Db, DbOptions};

const DEFAULT_URL: &str = "postgresql://postgres:postgres@127.0.0.1:55432/lazypock_test";

fn url() -> String {
    std::env::var("LAZYPOCK_TEST_DATABASE_URL").unwrap_or_else(|_| DEFAULT_URL.to_string())
}

#[tokio::test]
async fn sql_runs_in_order_and_describes_the_schema() {
    let db = match Db::connect(&url(), &DbOptions::default()).await {
        Ok(db) => db,
        Err(e) => {
            eprintln!("skipping: no test database at {} ({e})", url());
            return;
        }
    };

    let outcome = run(
        &db,
        "drop table if exists zz_sql_console_test; \
         create table zz_sql_console_test (id int, name text); \
         insert into zz_sql_console_test values (1, 'a'), (2, null); \
         select * from zz_sql_console_test order by id",
    )
    .await
    .expect("the statements run");

    assert_eq!(outcome.results.len(), 4);
    let select = &outcome.results[3];
    assert_eq!(select.columns, ["id", "name"]);
    assert_eq!(
        select.rows,
        vec![
            vec![Some("1".into()), Some("a".into())],
            vec![Some("2".into()), None],
        ]
    );
    assert!(!select.truncated);

    let big = run(&db, "select g from generate_series(1, 1001) g")
        .await
        .expect("the statement runs");
    assert_eq!(big.results[0].rows.len(), MAX_ROWS);
    assert!(big.results[0].truncated);

    let schema = schema(&db).await.expect("the schema is read");
    let table = schema
        .iter()
        .find(|table| table.name == "zz_sql_console_test")
        .expect("the new table is listed");
    assert_eq!(
        table
            .columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "name"]
    );

    let err = run(&db, "select * from zz_no_such_table")
        .await
        .err()
        .expect("an unknown table is an error");
    assert!(err.to_string().contains("zz_no_such_table"), "{err}");
}
