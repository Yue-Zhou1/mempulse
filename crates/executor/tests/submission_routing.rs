#[tokio::test]
async fn routing_policy_sends_private_bundle_when_private_route_is_selected() {
    let router = executor::SubmissionRouter::default();
    let execution = executor::ExecutionRequest::new("backrun");

    let outcome = router
        .submit(execution, executor::RouteKind::PrivateBundle)
        .await
        .unwrap();

    assert_eq!(outcome.route, "private_bundle");
}
