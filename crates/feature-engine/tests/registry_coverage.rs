use feature_engine::registry::ProtocolRegistry;

fn address(name: &str) -> [u8; 20] {
    match name {
        "uniswap-v3" => [
            0x68, 0xb3, 0x46, 0x58, 0x33, 0xfb, 0x72, 0xa7, 0x0e, 0xcd, 0xf4, 0x85, 0xe0, 0xe4,
            0xc7, 0xbd, 0x86, 0x65, 0xfc, 0x45,
        ],
        "curve-router" => [
            0x99, 0xa5, 0x84, 0x82, 0xbd, 0x75, 0xcb, 0xab, 0x83, 0xb2, 0x7e, 0xc0, 0x3c, 0xa6,
            0x8f, 0xf4, 0x89, 0xb5, 0x78, 0x8f,
        ],
        other => panic!("unsupported address fixture: {other}"),
    }
}

#[test]
fn registry_covers_target_execution_protocols() {
    let registry = ProtocolRegistry::default_mainnet();
    assert_eq!(
        registry.classify(Some(address("uniswap-v3")), None),
        "uniswap-v3"
    );
    assert_eq!(
        registry.classify(Some(address("curve-router")), None),
        "curve"
    );
}
