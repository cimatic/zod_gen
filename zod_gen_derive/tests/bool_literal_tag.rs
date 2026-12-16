//! Boolean-literal tags: a bool field pinned to a literal so it can discriminate.
//!
//! A response envelope is `{ok: true, data}` or `{ok: false, error}`. Rust models the
//! tag as `ok: bool`, which by default generates `z.boolean()` and cannot discriminate -
//! `{ok:false, data:...}` would validate against the success branch. `#[zod(literal_bool)]`
//! pins the value so the union is exact.

use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema as _;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Serialize, Deserialize)]
struct SuccessEnvelope {
    #[zod(literal_bool = true)]
    ok: bool,
    data: String,
}

#[derive(ZodSchema, Serialize, Deserialize)]
struct FailureEnvelope {
    #[zod(literal_bool = false)]
    ok: bool,
    error: String,
}

#[test]
fn a_pinned_true_bool_becomes_a_literal() {
    assert_eq!(
        SuccessEnvelope::zod_schema(),
        "z.object({\n  ok: z.literal(true),\n  data: z.string()\n})"
    );
}

#[test]
fn a_pinned_false_bool_becomes_a_literal() {
    assert_eq!(
        FailureEnvelope::zod_schema(),
        "z.object({\n  ok: z.literal(false),\n  error: z.string()\n})"
    );
}

#[test]
fn an_unpinned_bool_stays_a_boolean() {
    #[derive(ZodSchema, Serialize, Deserialize)]
    struct Plain {
        ok: bool,
    }
    assert_eq!(Plain::zod_schema(), "z.object({\n  ok: z.boolean()\n})");
}
