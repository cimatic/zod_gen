extern crate proc_macro;

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Attribute, Data, DeriveInput, Fields, LitStr};

#[derive(Clone)]
enum EnumRepresentation {
    ExternallyTagged,
    InternallyTagged { tag: String },
    AdjacentlyTagged { tag: String, content: String },
    Untagged,
}

/// `#[serde(rename_all = "...")]` on a container: how field names are cased on the wire.
///
/// Without this the generated schema used the RUST field names, so a struct serialized
/// as camelCase produced a schema demanding snake_case - a contract that silently
/// disagreed with the payload it claimed to describe.
/// True when the container carries `#[zod(strict)]`.
///
/// Deliberately separate from the field-level `#[zod(...)]` attributes: this one
/// describes the OBJECT MODE, not a field type.
fn container_is_strict(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        if !attr.path().is_ident("zod") {
            return false;
        }
        let mut found = false;
        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("strict") {
                found = true;
            }
            Ok(())
        });
        found
    })
}

fn find_serde_rename_all(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if !attr.path().is_ident("serde") {
            continue;
        }
        let attr_str = quote!(#attr).to_string();
        let Some(idx) = find_exact_token(&attr_str, "rename_all") else { continue };
        let rest = &attr_str[idx..];
        // The value is the FIRST quoted string after "rename_all". Index it on `rest`
        // directly: the previous version computed the closing quote relative to a
        // sub-slice and then sliced `rest` with it, producing a wrong range (and an
        // empty/mangled string) instead of the rule name.
        let Some(open) = rest.find('"') else { continue };
        let Some(len) = rest[open + 1..].find('"') else { continue };
        return Some(rest[open + 1..open + 1 + len].to_string());
    }
    None
}

/// Apply a serde `rename_all` rule to one field name.
fn apply_rename_all(name: &str, rule: &str) -> String {
    match rule {
        "camelCase" => {
            let mut out = String::new();
            let mut upper_next = false;
            for (i, ch) in name.chars().enumerate() {
                if ch == '_' {
                    upper_next = true;
                } else if upper_next {
                    out.extend(ch.to_uppercase());
                    upper_next = false;
                } else if i == 0 {
                    out.extend(ch.to_lowercase());
                } else {
                    out.push(ch);
                }
            }
            out
        }
        // Rust convention is PascalCase for variants and snake_case for fields. serde's
        // "snake_case" rule converts BOTH, so returning the name unchanged left variants
        // as 'Task' while the wire emitted "task".
        "snake_case" => {
            let mut out = String::new();
            for (i, ch) in name.chars().enumerate() {
                if ch.is_uppercase() {
                    if i != 0 {
                        out.push('_');
                    }
                    out.extend(ch.to_lowercase());
                } else {
                    out.push(ch);
                }
            }
            out
        }
        "PascalCase" => {
            let camel = apply_rename_all(name, "camelCase");
            let mut c = camel.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        }
        "SCREAMING_SNAKE_CASE" => name.to_uppercase(),
        // serde's single-word rules. Missing these left the name unchanged, so an enum
        // marked #[serde(rename_all = "lowercase")] still generated z.literal('Plan')
        // while the wire sent "plan".
        "lowercase" => name.to_lowercase(),
        "UPPERCASE" => name.to_uppercase(),
        "kebab-case" => name.replace('_', "-"),
        "SCREAMING-KEBAB-CASE" => name.to_uppercase().replace('_', "-"),
        _ => name.to_string(),
    }
}

/// A field's wire name.
///
/// `found` is what the attribute scan produced: an explicit `rename = "..."` (already
/// final) or the Rust identifier (which the container's `rename_all` rule must still
/// transform). The scan cannot tell the two apart afterwards, so the container rule is
/// applied only when the name is the plain identifier - which is exactly when the
/// explicit-rename path produced nothing.
fn rename_for(found: String, ident: &str, rename_all: Option<&str>) -> String {
    if found != ident {
        return found; // explicit rename: final spelling
    }
    match rename_all {
        Some(rule) => apply_rename_all(&found, rule),
        None => found,
    }
}

/// Find `token` in `haystack` as a whole identifier (not as a prefix of a longer one).
fn find_exact_token(haystack: &str, token: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(token) {
        let at = from + rel;
        let before_ok = at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        let end = at + token.len();
        let after_ok = end >= bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
        if before_ok && after_ok {
            return Some(at);
        }
        from = end;
    }
    None
}

fn find_serde_rename_from_attrs(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if attr.path().is_ident("serde") {
            let attr_str = quote!(#attr).to_string();
            // "rename" must match as a whole token: a substring search also matched
            // "rename_all" and returned "all" as an explicit field rename, which
            // silently replaced every field name with "all".
            let Some(rename_start) = find_exact_token(&attr_str, "rename") else {
                continue;
            };
            {
                let rename_part = &attr_str[rename_start..];
                if let Some(quote_start) = rename_part.find('"') {
                    if let Some(quote_end) = rename_part[quote_start + 1..].find('"') {
                        let rename_value =
                            &rename_part[quote_start + 1..quote_start + 1 + quote_end];
                        return Some(rename_value.to_string());
                    }
                }
            }
        }
    }
    None
}

/// A variant's wire name: an explicit `#[serde(rename)]` wins, otherwise the enum's
/// `rename_all` rule is applied to the Rust identifier.
///
/// Ignoring this made a schema say `z.literal('Task')` for a value the wire emits as
/// `"task"` - a contract that rejected every real payload.
fn extract_serde_rename_variant(variant: &syn::Variant, rename_all: Option<&str>) -> String {
    match find_serde_rename_from_attrs(&variant.attrs) {
        Some(explicit) => explicit,
        None => {
            let ident = variant.ident.to_string();
            match rename_all {
                Some(rule) => apply_rename_all(&ident, rule),
                None => ident,
            }
        }
    }
}

fn find_serde_tag_from_attrs(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if attr.path().is_ident("serde") {
            let attr_str = quote!(#attr).to_string();
            if let Some(tag_start) = attr_str.find("tag") {
                let tag_part = &attr_str[tag_start..];
                if let Some(quote_start) = tag_part.find('"') {
                    if let Some(quote_end) = tag_part[quote_start + 1..].find('"') {
                        let tag_value = &tag_part[quote_start + 1..quote_start + 1 + quote_end];
                        return Some(tag_value.to_string());
                    }
                }
            }
        }
    }
    None
}

fn find_serde_content_from_attrs(attrs: &[Attribute]) -> Option<String> {
    for attr in attrs {
        if attr.path().is_ident("serde") {
            let attr_str = quote!(#attr).to_string();
            if let Some(content_start) = attr_str.find("content") {
                let content_part = &attr_str[content_start..];
                if let Some(quote_start) = content_part.find('"') {
                    if let Some(quote_end) = content_part[quote_start + 1..].find('"') {
                        let content_value =
                            &content_part[quote_start + 1..quote_start + 1 + quote_end];
                        return Some(content_value.to_string());
                    }
                }
            }
        }
    }
    None
}

/// `#[zod(literal_bool = true|false)]`: pin a bool field to a literal, so it can act
/// as a discriminated-union tag instead of generating `z.boolean()`.
/// `#[serde(skip_serializing_if = "...")]`: the key is omitted when the condition holds.
/// The schema must therefore make that field optional, or it rejects real payloads.
/// `#[serde(default)]`: the field may be OMITTED from the JSON and serde fills it in.
///
/// Such a field must be `.optional()` in the schema; without this, a payload that relies
/// on the default is rejected as missing a required key.
fn has_serde_default(attrs: &[Attribute]) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("serde") {
            continue;
        }
        let attr_str = quote!(#attr).to_string();
        if find_exact_token(&attr_str, "default").is_some() {
            return true;
        }
    }
    false
}

fn has_skip_serializing_if(attrs: &[Attribute]) -> bool {
    for attr in attrs {
        if !attr.path().is_ident("serde") {
            continue;
        }
        let attr_str = quote!(#attr).to_string();
        if find_exact_token(&attr_str, "skip_serializing_if").is_some() {
            return true;
        }
    }
    false
}

fn find_zod_literal_bool(attrs: &[Attribute]) -> Option<bool> {
    for attr in attrs {
        if !attr.path().is_ident("zod") {
            continue;
        }
        let mut found: Option<bool> = None;
        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("literal_bool") {
                let value = meta.value()?;
                let lit: syn::LitBool = value.parse()?;
                found = Some(lit.value);
            }
            Ok(())
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

fn has_serde_untagged(attrs: &[Attribute]) -> bool {
    for attr in attrs {
        if attr.path().is_ident("serde") {
            let attr_str = quote!(#attr).to_string();
            if attr_str.contains("untagged") {
                return true;
            }
        }
    }
    false
}

fn parse_enum_serde_attrs(attrs: &[Attribute]) -> Result<EnumRepresentation, String> {
    let has_untagged = has_serde_untagged(attrs);
    let tag = find_serde_tag_from_attrs(attrs);
    let content = find_serde_content_from_attrs(attrs);

    if has_untagged {
        if tag.is_some() || content.is_some() {
            return Err("enum cannot be both untagged and internally tagged".to_string());
        }
        return Ok(EnumRepresentation::Untagged);
    }

    if let Some(t) = tag {
        if let Some(c) = content {
            return Ok(EnumRepresentation::AdjacentlyTagged { tag: t, content: c });
        } else {
            return Ok(EnumRepresentation::InternallyTagged { tag: t });
        }
    }

    Ok(EnumRepresentation::ExternallyTagged)
}

#[proc_macro_derive(ZodSchema, attributes(zod))]
pub fn derive_zod_schema(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let name_span = name.span();

    // The container's serde casing rule, so generated field names match the wire.
    let rename_all = find_serde_rename_all(&input.attrs);

    let expanded = match input.data {
        Data::Struct(data_struct) => match data_struct.fields {
            Fields::Named(fields_named) => {
                let fields = fields_named.named.iter().map(|f| {
                    let ident = f.ident.as_ref().unwrap();
                    let ident_name = rename_for(
                        find_serde_rename_from_attrs(&f.attrs).unwrap_or_else(|| ident.to_string()), &ident.to_string(), rename_all.as_deref());
                    let field_name = LitStr::new(&ident_name, ident.span());
                    let ty = &f.ty;
                    match find_zod_literal_bool(&f.attrs) {
                        Some(lit) => quote! {
                            (#field_name, zod_gen::zod_literal_bool(#lit).as_str())
                        },
                        None => {
                            let skipped = has_skip_serializing_if(&f.attrs);
                            if skipped {
                                quote! {
                                    (#field_name, { let base = <#ty as zod_gen::ZodSchema>::zod_schema(); zod_gen::zod_optional_nullable(&base) }.as_str())
                                }
                            } else {
                                quote! {
                                    (#field_name, <#ty as zod_gen::ZodSchema>::zod_schema().as_str())
                                }
                            }
                        },
                    }
                });
                // `#[zod(strict)]` on the container asks for the rejecting form at the
                // SOURCE, so a generated schema needs no client-side override to refuse
                // unexpected keys. The default stays permissive so the same schema can
                // still READ a payload a newer peer added fields to.
                let strict = container_is_strict(&input.attrs);
                let build = if strict {
                    quote! { zod_gen::zod_object_strict(&[#(#fields),*]) }
                } else {
                    quote! { zod_gen::zod_object(&[#(#fields),*]) }
                };
                quote! {
                    impl zod_gen::ZodSchema for #name {
                        fn zod_schema() -> String {
                            #build
                        }
                    }
                }
            }
            _ => {
                return syn::Error::new(
                    name_span,
                    "ZodSchema derive only supports structs with named fields",
                )
                .to_compile_error()
                .into();
            }
        },
        Data::Enum(data_enum) => {
            let rename_all = find_serde_rename_all(&input.attrs);
            let representation = parse_enum_serde_attrs(&input.attrs)
                .expect("Failed to parse serde enum attributes");

            match representation {
                EnumRepresentation::ExternallyTagged => {
                    let all_unit = data_enum
                        .variants
                        .iter()
                        .all(|v| matches!(v.fields, Fields::Unit));

                    if all_unit {
                        let literal_variants: Vec<proc_macro2::TokenStream> = data_enum
                            .variants
                            .iter()
                            .map(|v| {
                                let renamed = extract_serde_rename_variant(v, rename_all.as_deref());
                                let lit = LitStr::new(&renamed, v.ident.span());
                                quote! { zod_gen::zod_literal(#lit) }
                            })
                            .collect();
                        quote! {
                            impl zod_gen::ZodSchema for #name {
                                fn zod_schema() -> String {
                                    let owned: Vec<String> = vec![#(#literal_variants.to_string()),*];
                                    let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
                                    zod_gen::zod_union(&refs)
                                }
                            }
                        }
                    } else {
                        let variant_schemas: Vec<proc_macro2::TokenStream> = data_enum.variants.iter().map(|v| {
                            let renamed = extract_serde_rename_variant(v, rename_all.as_deref());
                            let var_lit = LitStr::new(&renamed, v.ident.span());

                            match &v.fields {
                                Fields::Unit => {
                                    quote! {
                                        zod_gen::zod_literal(#var_lit)
                                    }
                                }
                                Fields::Unnamed(fields) => {
                                    if fields.unnamed.len() == 1 {
                                        let field_ty = &fields.unnamed.first().unwrap().ty;
                                        quote! {
                                            {
                                                let lit = zod_gen::zod_literal(#var_lit);
                                                let payload = <#field_ty as zod_gen::ZodSchema>::zod_schema();
                                                zod_gen::zod_object(&[(#var_lit, payload.as_str())])
                                            }
                                        }
                                } else {
                                    let inner_fields: Vec<proc_macro2::TokenStream> = fields.unnamed.iter().map(|f| {
                                        let field_ty = &f.ty;
                                        quote! { <#field_ty as zod_gen::ZodSchema>::zod_schema().as_str() }
                                    }).collect();
                                        quote! {
                                            {
                                                let lit = zod_gen::zod_literal(#var_lit);
                                                let inner = zod_gen::zod_tuple(&[#(#inner_fields),*]);
                                                zod_gen::zod_object(&[(#var_lit, inner.as_str())])
                                            }
                                        }
                                    }
                                }
                                Fields::Named(fields) => {
                                    let inner_fields: Vec<proc_macro2::TokenStream> = fields.named.iter().map(|f| {
                                        let ident = f.ident.as_ref().unwrap();
                                        let field_name = rename_for(find_serde_rename_from_attrs(&f.attrs).unwrap_or_else(|| ident.to_string()), &ident.to_string(), rename_all.as_deref());
                                        let name_lit = LitStr::new(&field_name, ident.span());
                                        let field_ty = &f.ty;
                                        match find_zod_literal_bool(&f.attrs) {
                                            Some(lit) => quote! {
                                                (#name_lit, zod_gen::zod_literal_bool(#lit).as_str())
                                            },
                                            None => quote! {
                                                (#name_lit, <#field_ty as zod_gen::ZodSchema>::zod_schema().as_str())
                                            },
                                        }
                                    }).collect();
                                    // An UNTAGGED variant flattens into the payload
                                    // shape itself, so `#[zod(strict)]` on the enum must
                                    // reach this object or the attribute would silently
                                    // apply to nothing.
                                    let strict = container_is_strict(&input.attrs);
                                    let build = if strict {
                                        quote! {
                                            {
                                                let lit = zod_gen::zod_literal(#var_lit);
                                                let inner = zod_gen::zod_object_strict(&[#(#inner_fields),*]);
                                                zod_gen::zod_object_strict(&[(#var_lit, inner.as_str())])
                                            }
                                        }
                                    } else {
                                        quote! {
                                            {
                                                let lit = zod_gen::zod_literal(#var_lit);
                                                let inner = zod_gen::zod_object(&[#(#inner_fields),*]);
                                                zod_gen::zod_object(&[(#var_lit, inner.as_str())])
                                            }
                                        }
                                    };
                                    build
                                }
                            }
                        }).collect();

                        quote! {
                            impl zod_gen::ZodSchema for #name {
                                fn zod_schema() -> String {
                                    let owned: Vec<String> = vec![#(#variant_schemas.to_string()),*];
                                    let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
                                    zod_gen::zod_union(&refs)
                                }
                            }
                        }
                    }
                }
                EnumRepresentation::InternallyTagged { tag } => {
                    let tag_lit = LitStr::new(&tag, name_span);

                    for variant in &data_enum.variants {
                        match &variant.fields {
                            Fields::Unnamed(fields) => {
                                if fields.unnamed.len() != 1 {
                                    return syn::Error::new_spanned(
                                        variant,
                                        "#[serde(tag = \"...\")] cannot be used with tuple variants",
                                    )
                                    .to_compile_error()
                                    .into();
                                }
                            }
                            Fields::Unit => {}
                            Fields::Named(_) => {}
                        }
                    }

                    let variant_schemas: Vec<proc_macro2::TokenStream> = data_enum.variants.iter().map(|v| {
                        let renamed = extract_serde_rename_variant(v, rename_all.as_deref());
                        let var_lit = LitStr::new(&renamed, v.ident.span());

                        match &v.fields {
                            Fields::Unit => {
                                quote! {
                                    zod_gen::zod_object(&[(#tag_lit, zod_gen::zod_literal(#var_lit).as_str())])
                                }
                            }
                            Fields::Unnamed(fields) => {
                                if fields.unnamed.len() == 1 {
                                    let field_ty = &fields.unnamed.first().unwrap().ty;
                                    let tag_obj = quote! {
                                        zod_gen::zod_object(&[(#tag_lit, zod_gen::zod_literal(#var_lit).as_str())])
                                    };
                                    quote! {
                                        {
                                            let tag_obj = #tag_obj;
                                            let payload = <#field_ty as zod_gen::ZodSchema>::zod_schema();
                                            zod_gen::zod_intersection(&tag_obj, &payload)
                                        }
                                    }
                                } else {
                                    #[allow(clippy::useless_conversion, clippy::needless_return)]
                                    {
                                        return syn::Error::new_spanned(
                                            v,
                                            "#[serde(tag = \"...\")] cannot be used with tuple variants",
                                        )
                                        .to_compile_error()
                                        .into();
                                    }
                                }
                            }
                            Fields::Named(fields) => {
                                let inner_fields: Vec<proc_macro2::TokenStream> = fields.named.iter().map(|f| {
                                    let ident = f.ident.as_ref().unwrap();
                                    let field_name = rename_for(find_serde_rename_from_attrs(&f.attrs).unwrap_or_else(|| ident.to_string()), &ident.to_string(), rename_all.as_deref());
                                    let name_lit = LitStr::new(&field_name, ident.span());
                                    let field_ty = &f.ty;
                                    let skipped = has_skip_serializing_if(&f.attrs);
                                    if skipped {
                                        quote! { (#name_lit, { let inner = <#field_ty as zod_gen::ZodSchema>::zod_schema(); zod_gen::zod_optional_nullable(&inner) }.as_str()) }
                                    } else {
                                        quote! { (#name_lit, <#field_ty as zod_gen::ZodSchema>::zod_schema().as_str()) }
                                    }
                                }).collect();
                                quote! {
                                    {
                                        let lit = zod_gen::zod_literal(#var_lit);
                                        zod_gen::zod_object(&[(#tag_lit, lit.as_str()), #(#inner_fields),*])
                                    }
                                }
                            }
                        }
                    }).collect();

                    quote! {
                        impl zod_gen::ZodSchema for #name {
                            fn zod_schema() -> String {
                                let owned: Vec<String> = vec![#(#variant_schemas.to_string()),*];
                                let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
                                zod_gen::zod_discriminated_union(#tag_lit, &refs)
                            }
                        }
                    }
                }
                EnumRepresentation::AdjacentlyTagged { tag, content } => {
                    let tag_lit = LitStr::new(&tag, name_span);
                    let content_lit = LitStr::new(&content, name_span);

                    let variant_schemas: Vec<proc_macro2::TokenStream> = data_enum.variants.iter().map(|v| {
                        let renamed = extract_serde_rename_variant(v, rename_all.as_deref());
                        let var_lit = LitStr::new(&renamed, v.ident.span());

                        match &v.fields {
                            Fields::Unit => {
                                quote! {
                                    zod_gen::zod_object(&[(#tag_lit, zod_gen::zod_literal(#var_lit).as_str())])
                                }
                            }
                            Fields::Unnamed(fields) => {
                                if fields.unnamed.len() == 1 {
                                    let field_ty = &fields.unnamed.first().unwrap().ty;
                                    quote! {
                                        {
                                            let lit = zod_gen::zod_literal(#var_lit);
                                            let payload = <#field_ty as zod_gen::ZodSchema>::zod_schema();
                                            zod_gen::zod_object(&[(#tag_lit, lit.as_str()), (#content_lit, payload.as_str())])
                                        }
                                    }
                                } else {
                                    let inner_fields: Vec<proc_macro2::TokenStream> = fields.unnamed.iter().map(|f| {
                                        let field_ty = &f.ty;
                                        quote! { <#field_ty as zod_gen::ZodSchema>::zod_schema().as_str() }
                                    }).collect();
                                    quote! {
                                        {
                                            let lit = zod_gen::zod_literal(#var_lit);
                                            let payload = zod_gen::zod_tuple(&[#(#inner_fields),*]);
                                            zod_gen::zod_object(&[(#tag_lit, lit.as_str()), (#content_lit, payload.as_str())])
                                        }
                                    }
                                }
                            }
                            Fields::Named(fields) => {
                                let inner_fields: Vec<proc_macro2::TokenStream> = fields.named.iter().map(|f| {
                                    let ident = f.ident.as_ref().unwrap();
                                    let field_name = rename_for(find_serde_rename_from_attrs(&f.attrs).unwrap_or_else(|| ident.to_string()), &ident.to_string(), rename_all.as_deref());
                                    let name_lit = LitStr::new(&field_name, ident.span());
                                    let field_ty = &f.ty;
                                    let skipped = has_skip_serializing_if(&f.attrs);
                                    if skipped {
                                        quote! { (#name_lit, { let inner = <#field_ty as zod_gen::ZodSchema>::zod_schema(); zod_gen::zod_optional_nullable(&inner) }.as_str()) }
                                    } else {
                                        quote! { (#name_lit, <#field_ty as zod_gen::ZodSchema>::zod_schema().as_str()) }
                                    }
                                }).collect();
                                quote! {
                                    {
                                        let lit = zod_gen::zod_literal(#var_lit);
                                        let payload = zod_gen::zod_object(&[#(#inner_fields),*]);
                                        zod_gen::zod_object(&[(#tag_lit, lit.as_str()), (#content_lit, payload.as_str())])
                                    }
                                }
                            }
                        }
                    }).collect();

                    quote! {
                        impl zod_gen::ZodSchema for #name {
                            fn zod_schema() -> String {
                                let owned: Vec<String> = vec![#(#variant_schemas.to_string()),*];
                                let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
                                zod_gen::zod_discriminated_union(#tag_lit, &refs)
                            }
                        }
                    }
                }
                EnumRepresentation::Untagged => {
                    let variant_schemas: Vec<proc_macro2::TokenStream> = data_enum.variants.iter().map(|v| {
                        match &v.fields {
                            Fields::Unit => {
                                quote! { zod_gen::zod_null() }
                            }
                            Fields::Unnamed(fields) => {
                                if fields.unnamed.len() == 1 {
                                    let field_ty = &fields.unnamed.first().unwrap().ty;
                                    quote! {
                                        <#field_ty as zod_gen::ZodSchema>::zod_schema()
                                    }
                                } else {
                                    let inner_fields: Vec<proc_macro2::TokenStream> = fields.unnamed.iter().map(|f| {
                                        let field_ty = &f.ty;
                                        quote! { <#field_ty as zod_gen::ZodSchema>::zod_schema().as_str() }
                                    }).collect();
                                    quote! {
                                        zod_gen::zod_tuple(&[#(#inner_fields),*])
                                    }
                                }
                            }
                            Fields::Named(fields) => {
                                let inner_fields: Vec<proc_macro2::TokenStream> = fields.named.iter().map(|f| {
                                    let ident = f.ident.as_ref().unwrap();
                                    let field_name = rename_for(find_serde_rename_from_attrs(&f.attrs).unwrap_or_else(|| ident.to_string()), &ident.to_string(), rename_all.as_deref());
                                    let name_lit = LitStr::new(&field_name, ident.span());
                                    let field_ty = &f.ty;
                                    match find_zod_literal_bool(&f.attrs) {
                                        Some(lit) => quote! {
                                            (#name_lit, zod_gen::zod_literal_bool(#lit).as_str())
                                        },
                                        None => {
                                            let skipped = has_skip_serializing_if(&f.attrs);
                                            quote! {
                                                (#name_lit, {
                                                    let base = <#field_ty as zod_gen::ZodSchema>::zod_schema();
                                                    if #skipped { zod_gen::zod_optional_nullable(&base) } else { base }
                                                }.as_str())
                                            }
                                        },
                                    }
                                }).collect();
                                // An UNTAGGED named variant flattens into the payload
                                // itself, so `#[zod(strict)]` on the enum must reach this
                                // object; otherwise the attribute applies to nothing.
                                if container_is_strict(&input.attrs) {
                                    quote! {
                                        zod_gen::zod_object_strict(&[#(#inner_fields),*])
                                    }
                                } else {
                                    quote! {
                                        zod_gen::zod_object(&[#(#inner_fields),*])
                                    }
                                }
                            }
                        }
                    }).collect();

                    quote! {
                        impl zod_gen::ZodSchema for #name {
                            fn zod_schema() -> String {
                                let owned: Vec<String> = vec![#(#variant_schemas.to_string()),*];
                                let refs: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
                                zod_gen::zod_union(&refs)
                            }
                        }
                    }
                }
            }
        }
        _ => {
            return syn::Error::new(
                name_span,
                "ZodSchema derive only supports structs and enums",
            )
            .to_compile_error()
            .into();
        }
    };

    TokenStream::from(expanded)
}
