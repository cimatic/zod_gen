use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema as _;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NestedKind { Plan, Completion }

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outer {
    kind: NestedKind,
}

#[test]
fn a_nested_enum_uses_its_own_casing() {
    let s = Outer::zod_schema();
    eprintln!("OUTER={s}");
    assert!(s.contains("'plan'"), "{s}");
}
