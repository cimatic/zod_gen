//! `skip_serializing_if`: an omitted key must be OPTIONAL, not merely nullable.

use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema as _;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Serialize, Deserialize)]
struct Skipped {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<Vec<String>>,
    always: Option<String>,
}

#[test]
fn a_skipped_option_is_optional_and_nullable() {
    let schema = Skipped::zod_schema();
    assert!(
        schema.contains("scope: z.array(z.string()).nullable().optional()"),
        "{schema}"
    );
}

#[test]
fn an_unskipped_option_stays_nullable_only() {
    let schema = Skipped::zod_schema();
    assert!(schema.contains("always: z.string().nullable()"), "{schema}");
    assert!(!schema.contains("always: z.string().nullable().optional()"), "{schema}");
}
