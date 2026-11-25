//! `#[psync::graph(profile)]`: compile the function as written, timing every statement that
//! awaits, for `psync-predict` (see `psync::profile`).
//!
//! A statement is timed when it awaits outside any nested block; statements inside its blocks are
//! timed on their own, so no cost is counted twice. Async blocks and closures are separate
//! futures and are left alone. Each statement reports `line!()` at its own span, the line its
//! first token is on, which is the line psync's report gives its node.
use proc_macro2::TokenStream;
use quote::quote_spanned;
use syn::{spanned::Spanned, visit::Visit, visit_mut::VisitMut};

pub(crate) fn instrument(block: &mut syn::Block, krate: &TokenStream) {
    Profile { krate }.visit_block_mut(block);
}

struct Profile<'a> {
    krate: &'a TokenStream,
}

/// Whether `stmt` awaits outside any nested block, closure or async block.
fn awaits_directly(stmt: &syn::Stmt) -> bool {
    struct A(bool);
    impl<'ast> Visit<'ast> for A {
        fn visit_expr_await(&mut self, _: &'ast syn::ExprAwait) {
            self.0 = true;
        }
        fn visit_block(&mut self, _: &'ast syn::Block) {}
        fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
        fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
        fn visit_item(&mut self, _: &'ast syn::Item) {}
    }
    let mut a = A(false);
    a.visit_stmt(stmt);
    a.0
}

impl VisitMut for Profile<'_> {
    fn visit_expr_closure_mut(&mut self, _: &mut syn::ExprClosure) {}
    fn visit_expr_async_mut(&mut self, _: &mut syn::ExprAsync) {}
    fn visit_item_mut(&mut self, _: &mut syn::Item) {}

    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        let k = self.krate;
        let mut out = Vec::with_capacity(block.stmts.len());
        for mut stmt in std::mem::take(&mut block.stmts) {
            syn::visit_mut::visit_stmt_mut(self, &mut stmt);
            if !awaits_directly(&stmt) {
                out.push(stmt);
                continue;
            }
            let line = quote_spanned!(stmt.span()=> ::core::line!());
            let start: syn::Stmt = syn::parse_quote! {
                let __psync_profile = #k::__private::profile_start();
            };
            let end: syn::Stmt = syn::parse_quote! {
                #k::__private::profile_end(__psync_profile, #line);
            };
            match stmt {
                // The block's value: time it, then hand it on.
                syn::Stmt::Expr(e, None) => {
                    let wrapped: syn::Expr = syn::parse_quote! {{
                        let __psync_profile = #k::__private::profile_start();
                        let __psync_value = #e;
                        #k::__private::profile_end(__psync_profile, #line);
                        __psync_value
                    }};
                    out.push(syn::Stmt::Expr(wrapped, None));
                }
                stmt => {
                    out.push(start);
                    out.push(stmt);
                    out.push(end);
                }
            }
        }
        block.stmts = out;
    }
}
