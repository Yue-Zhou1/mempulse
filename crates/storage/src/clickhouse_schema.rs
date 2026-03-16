//! ClickHouse DDL helpers for the event storage schema.

use serde::{Deserialize, Serialize};

pub const DEFAULT_CLICKHOUSE_TTL_HOURS: u16 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
/// Retention settings used when rendering ClickHouse schema DDL.
pub struct ClickHouseSchemaConfig {
    pub ttl_hours: u16,
}

impl Default for ClickHouseSchemaConfig {
    fn default() -> Self {
        Self {
            ttl_hours: DEFAULT_CLICKHOUSE_TTL_HOURS,
        }
    }
}

/// Returns the full ClickHouse DDL required by this crate.
pub fn clickhouse_schema_ddl(config: ClickHouseSchemaConfig) -> Vec<String> {
    vec![
        "CREATE DATABASE IF NOT EXISTS mev_v2".to_owned(),
        clickhouse_event_table_ddl(config),
    ]
}

/// Returns the ClickHouse DDL for the append-only events table.
pub fn clickhouse_event_table_ddl(config: ClickHouseSchemaConfig) -> String {
    format!(
        "CREATE TABLE IF NOT EXISTS mev_v2.events (
    seq_id UInt64,
    ingest_ts_unix_ms Int64,
    ingest_ts_mono_ns UInt64,
    source_id String,
    payload_json String
) ENGINE = MergeTree()
PARTITION BY toStartOfHour(toDateTime(ingest_ts_unix_ms / 1000))
ORDER BY (seq_id, ingest_ts_mono_ns)
TTL toDateTime(ingest_ts_unix_ms / 1000) + INTERVAL {} HOUR
SETTINGS merge_with_ttl_timeout = 300",
        config.ttl_hours.max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::{ClickHouseSchemaConfig, clickhouse_event_table_ddl, clickhouse_schema_ddl};

    #[test]
    fn schema_ddl_contains_retention_interval() {
        let ddl = clickhouse_event_table_ddl(ClickHouseSchemaConfig { ttl_hours: 2 });
        assert!(ddl.contains("INTERVAL 2 HOUR"));
        assert!(ddl.contains("toStartOfHour"));
        assert!(ddl.contains("ENGINE = MergeTree()"));
        assert!(ddl.contains("merge_with_ttl_timeout = 300"));
    }

    #[test]
    fn schema_ddl_emits_database_and_table_statements() {
        let ddl = clickhouse_schema_ddl(ClickHouseSchemaConfig::default());
        assert_eq!(ddl.len(), 2);
        assert!(ddl[0].contains("CREATE DATABASE IF NOT EXISTS"));
        assert!(ddl[1].contains("CREATE TABLE IF NOT EXISTS"));
    }
}
