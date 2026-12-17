use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Debug, Serialize, Deserialize)]
#[serde(untagged)]
#[zod(strict)]
enum Env {
    Ok { ok: bool, data: String },
    Err { ok: bool, error: String },
}

fn main() {
    let s = Env::zod_schema();
    println!("{s}");
    assert!(s.contains(".strict()"), "untagged + #[zod(strict)] must be strict");
}
