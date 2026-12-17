use super::fixture::*;
use serde_json::json;

#[test]
fn status_reports_locations_coverage_and_the_retry_period() {
    let mut f = Fixture::new();
    f.save("k", "# Note\n\nBody.\n", json!({}));
    let status = f.ok("status", json!({}));
    assert_eq!(status["archive_dir"], f.root().to_str().unwrap());
    let index_dir = status["index_dir"].as_str().unwrap();
    assert!(!std::path::Path::new(index_dir).starts_with(f.root()));
    assert_eq!(status["documents"], 1);
    assert_eq!(status["coverage"]["text"], "complete");
    assert_eq!(status["coverage"]["semantic"], "unavailable");
    assert_eq!(status["retry_period_days"], 30);
}

#[test]
fn an_unknown_operation_is_malformed() {
    let mut f = Fixture::new();
    assert_eq!(f.error_code("frobnicate", json!({})), "malformed_request");
}
