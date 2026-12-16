//! The single-word serde casing rules.
//!
//! `lowercase` and `UPPERCASE` were missing from the rename table, so they fell through
//! to "leave the name alone". An enum marked `rename_all = "lowercase"` therefore
//! generated `z.literal('Plan')` while the wire sent `"plan"` - a schema that rejected
//! every real payload.

use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema as _;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Plan,
    Completion,
}

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
enum Shout {
    Yes,
    No,
}

#[test]
fn lowercase_variants_are_lowercase_literals() {
    let schema = Kind::zod_schema();
    assert!(schema.contains("z.literal('plan')"), "{schema}");
    assert!(schema.contains("z.literal('completion')"), "{schema}");
    assert!(!schema.contains("'Plan'"), "{schema}");
}

#[test]
fn uppercase_variants_are_uppercase_literals() {
    let schema = Shout::zod_schema();
    assert!(schema.contains("z.literal('YES')"), "{schema}");
    assert!(schema.contains("z.literal('NO')"), "{schema}");
}
