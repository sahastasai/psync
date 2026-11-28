//! Shared by the command-line tools (`cli` feature): finding a function in a file, and its
//! `#[psync::graph(..)]` options.
use crate::Options;
use syn::{ItemFn, spanned::Spanned, visit::Visit};

pub(crate) struct Find {
    line: usize,
    best: Option<(usize, ItemFn)>,
}
impl Find {
    fn consider(&mut self, f: ItemFn, span: proc_macro2::Span) {
        let (start, end) = (span.start().line, span.end().line);
        if start <= self.line
            && self.line <= end
            && self.best.as_ref().is_none_or(|(len, _)| end - start < *len)
        {
            self.best = Some((end - start, f));
        }
    }
}
impl<'ast> Visit<'ast> for Find {
    fn visit_item_fn(&mut self, f: &'ast ItemFn) {
        self.consider(f.clone(), f.span());
        syn::visit::visit_item_fn(self, f);
    }
    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        let item = ItemFn {
            attrs: f.attrs.clone(),
            vis: f.vis.clone(),
            sig: f.sig.clone(),
            block: Box::new(f.block.clone()),
        };
        self.consider(item, f.span());
        syn::visit::visit_impl_item_fn(self, f);
    }
    fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
        if let Some(block) = &f.default {
            let item = ItemFn {
                attrs: f.attrs.clone(),
                vis: syn::Visibility::Inherited,
                sig: f.sig.clone(),
                block: Box::new(block.clone()),
            };
            self.consider(item, f.span());
        }
        syn::visit::visit_trait_item_fn(self, f);
    }
}

/// The innermost function (free, `impl` method or trait default method) of `file` containing
/// `line`.
pub fn function_at(file: &syn::File, line: usize) -> Option<ItemFn> {
    let mut find = Find { line, best: None };
    find.visit_file(file);
    find.best.map(|(_, f)| f)
}

/// The function's own `#[psync::graph(..)]` (or `#[graph(..)]`) options; the defaults without one.
pub fn options_of(function: &ItemFn) -> syn::Result<Options> {
    match function
        .attrs
        .iter()
        .find(|a| a.path().segments.last().is_some_and(|s| s.ident == "graph"))
    {
        Some(a) => match &a.meta {
            syn::Meta::List(l) => Options::parse(l.tokens.clone()),
            _ => Options::parse(Default::default()),
        },
        None => Options::parse(Default::default()),
    }
}
