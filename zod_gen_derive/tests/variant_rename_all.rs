//! Variant casing follows the enum's `rename_all`, like the wire does.

use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema as _;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Item {
    Task { id: String },
    Phase { id: String },
}

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    InProgress,
    Done,
}

#[test]
fn tagged_variants_use_snake_case_literals() {
    let schema = Item::zod_schema();
    assert!(schema.contains("z.literal('task')"), "{schema}");
    assert!(schema.contains("z.literal('phase')"), "{schema}");
    assert!(!schema.contains("'Task'"), "{schema}");
}

#[test]
fn unit_variants_use_snake_case_literals() {
    let schema = Status::zod_schema();
    assert!(schema.contains("z.literal('in_progress')"), "{schema}");
    assert!(schema.contains("z.literal('done')"), "{schema}");
}

#[test]
fn without_rename_all_variants_keep_rust_names() {
    #[derive(ZodSchema, Serialize, Deserialize)]
    enum Plain {
        Task,
        Phase,
    }
    let schema = Plain::zod_schema();
    assert!(schema.contains("z.literal('Task')"), "{schema}");
}

/// Surfaces what find_serde_rename_all returns for a real enum attribute set.
#[test]
fn unit_variants_with_serde_rename_all_produce_snake_literals() {
    let schema = Status::zod_schema();
    eprintln!("STATUS_SCHEMA={schema}");
    assert!(schema.contains("in_progress"), "{schema}");
}
