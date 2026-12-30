//! Correction lineage on a real PostgreSQL server (a throwaway Testcontainers instance), not a mock.

use diesel::pg::PgConnection;
use diesel::{Connection, RunQueryDsl, sql_query};
use docula_core::BoundingBox;
use docula_core::SpatialSpan;
use docula_hitl::{
    ColdArchiveStore, CorrectionLineageTracker, LineageTableConfig, ReviewerContext, TriageItem,
    Uuid,
};
use docula_ocr::SpatialLayoutMap;
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::runners::AsyncRunner;

fn item() -> TriageItem {
    let bbox = BoundingBox::from_coords(0.1, 0.1, 0.9, 0.2).expect("box");
    let spans = vec![SpatialSpan::new("TOTAL 110".to_string(), bbox, 0, 1.0).expect("span")];
    TriageItem {
        id: Uuid::now_v7(),
        model_output: serde_json::json!({"total": 999.0}),
        reasons: vec!["total mismatch".to_string()],
        spatial_layout: SpatialLayoutMap::from_spans(spans, (100, 100)),
        confidence: 0.2,
        artifact_png: None,
    }
}

#[tokio::test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "needs a server that runs Linux containers, which the hosted macOS and Windows runners do not have; with Docker, run it with --ignored"
)]
async fn corrections_of_one_layout_form_a_lineage_in_postgres() {
    let container = Postgres::default()
        .start()
        .await
        .expect("postgres container");
    let port = container.get_host_port_ipv4(5432).await.expect("port");
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");

    let mut conn = PgConnection::establish(&url).expect("connect to postgres");
    sql_query(
        "CREATE TABLE correction_revisions (
            id INTEGER PRIMARY KEY,
            parent_id INTEGER,
            item_id TEXT NOT NULL,
            author TEXT NOT NULL,
            patch_summary TEXT NOT NULL
        )",
    )
    .execute(&mut conn)
    .expect("create table");
    let mut tracker =
        CorrectionLineageTracker::from_postgres_connection(conn, LineageTableConfig::default());
    assert_eq!(tracker.database_type(), "postgresql");

    let dir = tempfile::tempdir().expect("tempdir");
    let archive = ColdArchiveStore::new(dir.path()).expect("archive");
    let reviewer = ReviewerContext {
        user_id: Some("reviewer-1".to_string()),
        ..ReviewerContext::default()
    };
    let mut parent = None;
    for id in 1..=3 {
        let triad = archive
            .capture_correction(&item(), serde_json::json!({"total": 110.0}), &reviewer)
            .expect("capture");
        tracker
            .record_triad(id, parent, &triad)
            .expect("record in postgres");
        parent = Some(id);
    }

    assert_eq!(
        tracker.get_ancestor_lineage(3).expect("ancestors"),
        vec![3, 2, 1]
    );
    assert_eq!(
        tracker.get_descendant_lineage(1).expect("descendants"),
        vec![1, 2, 3]
    );
    assert_eq!(tracker.get_revision_depth(3).expect("depth"), 2);
}
