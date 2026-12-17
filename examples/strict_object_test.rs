//! `#[zod(strict)]` asks for the REJECTING object form at the source.
//!
//! The default stays permissive so a generated schema can still READ a payload a newer
//! peer added fields to; a container that must refuse unexpected keys declares strict.

use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Debug, Serialize, Deserialize)]
#[zod(strict)]
struct StrictEnvelope {
    ok: bool,
    data: String,
}

#[derive(ZodSchema, Debug, Serialize, Deserialize)]
struct PermissiveEnvelope {
    ok: bool,
}

fn main() {
    let strict = StrictEnvelope::zod_schema();
    assert!(
        strict.ends_with(".strict()"),
        "a #[zod(strict)] container must emit the strict object form, got: {strict}"
    );

    let permissive = PermissiveEnvelope::zod_schema();
    assert!(
        !permissive.contains(".strict()"),
        "the default must stay permissive, got: {permissive}"
    );

    println!("strict:     {strict}");
    println!("permissive: {permissive}");
}
