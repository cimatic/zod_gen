//! Both object modes are available; the default is the permissive one.
//!
//! Strictness belongs to the CLIENT: the same generated schema serves "validate a
//! payload" (reject unknown keys) and "read a payload tolerantly" (a newer server may
//! add fields). Hard-coding either mode would break the other use.

use zod_gen::{zod_object, zod_object_strict};

#[test]
fn the_default_object_is_zods_permissive_mode() {
    let schema = zod_object(&[("ok", "z.boolean()")]);
    assert_eq!(schema, "z.object({\n  ok: z.boolean()\n})");
    assert!(!schema.contains("strict"), "{schema}");
}

#[test]
fn the_strict_helper_appends_strict() {
    let schema = zod_object_strict(&[("ok", "z.boolean()")]);
    assert_eq!(schema, "z.object({\n  ok: z.boolean()\n}).strict()");
}
