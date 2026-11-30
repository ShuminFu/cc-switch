use super::*;

#[test]
fn pricing_file_parses_and_has_unique_models() {
    let data = builtin_pricing().unwrap();
    assert!(data.models.len() >= 174);
    let mut ids = std::collections::HashSet::new();
    for m in &data.models {
        assert!(ids.insert(m.model_id.as_str()), "duplicate {}", m.model_id);
        for v in [&m.input, &m.output, &m.cache_read, &m.cache_creation] {
            assert!(v.parse::<f64>().is_ok(), "{}: bad price {v}", m.model_id);
        }
    }
}

#[test]
fn repairs_never_overwrite_user_edited_prices() {
    let conn = Connection::open_in_memory().unwrap();
    Database::create_tables_on_conn(&conn).unwrap();
    let fix = &builtin_pricing().unwrap().repairs[0];
    // Row still at the old built-in value → repaired
    conn.execute(
        "DELETE FROM model_pricing WHERE model_id = ?1",
        [&fix.model_id],
    )
    .unwrap();
    conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million) VALUES (?1, 'x', ?2, ?3, ?4, ?5)",
            rusqlite::params![fix.model_id, fix.from.input, fix.from.output, fix.from.cache_read, fix.from.cache_creation],
        ).unwrap();
    Database::repair_current_model_pricing(&conn).unwrap();
    let cache_creation: String = conn
        .query_row(
            "SELECT cache_creation_cost_per_million FROM model_pricing WHERE model_id = ?1",
            [&fix.model_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cache_creation, fix.to.cache_creation);
    // User-edited row → untouched
    conn.execute(
        "UPDATE model_pricing SET input_cost_per_million = '123' WHERE model_id = ?1",
        [&fix.model_id],
    )
    .unwrap();
    conn.execute(
        "UPDATE model_pricing SET cache_creation_cost_per_million = ?2 WHERE model_id = ?1",
        rusqlite::params![fix.model_id, fix.from.cache_creation],
    )
    .unwrap();
    Database::repair_current_model_pricing(&conn).unwrap();
    let input: String = conn
        .query_row(
            "SELECT input_cost_per_million FROM model_pricing WHERE model_id = ?1",
            [&fix.model_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(input, "123");
}
