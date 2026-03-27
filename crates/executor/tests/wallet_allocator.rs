use executor::wallet_allocator::wallet_allocator;

#[test]
fn wallet_allocator_separates_nonce_domains_by_strategy_pool() {
    let assignment = wallet_allocator().assign("canary-backrun").unwrap();
    assert_eq!(assignment.pool, "pool-a");
}
