//! `#[palmor::command]`, `palmor::commands!` and `palmor::assets!`.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use std::path::{Path, PathBuf};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Error, FnArg, ItemFn, LitStr, Pat, Token, parse_macro_input};

/// Make a function callable from JavaScript with `invoke("name", { arg: value })`.
///
/// Commands run on a worker thread, so a long one does not freeze the window. Use
/// `#[palmor::command(inline)]` for short ones that should run on the window's thread.
#[proc_macro_attribute]
pub fn command(attr: TokenStream, item: TokenStream) -> TokenStream {
    let function = parse_macro_input!(item as ItemFn);
    let inline = match attr.to_string().as_str() {
        "" => false,
        "inline" => true,
        other => {
            let message = format!("unknown option `{other}`: the only option is `inline`");
            return Error::new_spanned(&function.sig.ident, message)
                .to_compile_error()
                .into();
        }
    };
    expand_command(function, inline)
        .unwrap_or_else(Error::into_compile_error)
        .into()
}

fn expand_command(function: ItemFn, inline: bool) -> syn::Result<proc_macro2::TokenStream> {
    let sig = &function.sig;
    if let Some(generic) = sig.generics.params.first() {
        return Err(Error::new_spanned(generic, "a command cannot be generic"));
    }
    if inline && let Some(token) = sig.asyncness {
        return Err(Error::new_spanned(
            token,
            "an async command cannot be `inline`: it would block the window",
        ));
    }
    let mut names = Vec::new();
    let mut types = Vec::new();
    for arg in &sig.inputs {
        let FnArg::Typed(arg) = arg else {
            return Err(Error::new_spanned(arg, "a command cannot take `self`"));
        };
        let Pat::Ident(pat) = &*arg.pat else {
            return Err(Error::new_spanned(
                &arg.pat,
                "a command argument must have a plain name",
            ));
        };
        names.push(pat.ident.clone());
        types.push(&arg.ty);
    }
    let (ident, vis) = (&sig.ident, &function.vis);
    let name = ident.to_string();
    let constant = format_ident!("__palmor_command_{}", ident);
    let keys = names
        .iter()
        .map(|n| n.to_string().trim_start_matches("r#").to_string());
    let vars: Vec<_> = (0..names.len()).map(|i| format_ident!("arg{i}")).collect();
    let call = quote!(#ident(#(#vars),*));
    let call = if sig.asyncness.is_some() {
        quote!(::palmor::__private::block_on(#call))
    } else {
        call
    };
    Ok(quote! {
        #function

        #[doc(hidden)]
        #[allow(non_upper_case_globals)]
        #vis const #constant: ::palmor::Command = ::palmor::Command::__new(#name, #inline, |call| {
            #[allow(unused_imports)]
            use ::palmor::__private::{Arg, Out, TakePlain as _, TakeSpecial as _};
            #[allow(unused_imports)]
            use ::palmor::__private::{ReplyBytes as _, ReplyBytesResult as _, ReplyPlain as _, ReplyResult as _};
            #(let #vars = (&&Arg::<#types>::NEW).take(call, #keys)?;)*
            (&&&&Out::new(#call)).reply()
        });
    })
}

struct Paths(Punctuated<syn::Path, Token![,]>);

impl Parse for Paths {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        Ok(Self(Punctuated::parse_terminated(input)?))
    }
}

/// List functions marked with `#[palmor::command]`: `commands![load, files::save]`
#[proc_macro]
pub fn commands(input: TokenStream) -> TokenStream {
    let Paths(paths) = parse_macro_input!(input as Paths);
    let constants = paths.into_iter().map(|mut path| {
        if let Some(last) = path.segments.last_mut() {
            last.ident = format_ident!("__palmor_command_{}", last.ident);
        }
        path
    });
    quote!([#(#constants),*]).into()
}

/// The UI folder, relative to `Cargo.toml`. Release builds embed every file, debug
/// builds read them from disk and reload the window when they change.
#[proc_macro]
pub fn assets(input: TokenStream) -> TokenStream {
    let dir = parse_macro_input!(input as LitStr);
    let root = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(dir.value());
    if !root.is_dir() {
        let message = format!("the folder {} does not exist", root.display());
        return Error::new_spanned(dir, message).to_compile_error().into();
    }
    let mut files = Vec::new();
    collect(&root, "", &mut files);
    files.sort();
    let entries = files.iter().map(|(name, path)| {
        let path = path.to_string_lossy();
        quote!((#name, ::core::include_bytes!(#path) as &'static [u8]))
    });
    let root = root.to_string_lossy();
    quote! {
        ::palmor::Assets::__new(#root, {
            #[cfg(debug_assertions)]
            { &[] }
            #[cfg(not(debug_assertions))]
            { &[#(#entries),*] }
        })
    }
    .into()
}

/// Every file below `dir`, except hidden ones
fn collect(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect(&path, &format!("{prefix}{name}/"), out);
        } else {
            out.push((format!("{prefix}{name}"), path));
        }
    }
}
