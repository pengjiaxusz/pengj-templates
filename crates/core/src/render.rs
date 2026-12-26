use minijinja::Environment;

use crate::context::RenderContext;
use crate::error::{CoreError, Result};

pub fn render_text(template: &str, ctx: &RenderContext) -> Result<String> {
    let mut env = Environment::new();
    env.add_template("t", template)
        .map_err(|e| CoreError::Render(e.to_string()))?;
    env.get_template("t")
        .unwrap()
        .render(minijinja::context! {
            project_name => ctx.project_name,
            project_slug => ctx.project_slug,
            year => ctx.year,
            layers => ctx.layers,
            options => ctx.options,
            has_submodules => ctx.has_submodules,
            repo_url => ctx.repo_url,
        })
        .map_err(|e| CoreError::Render(e.to_string()))
}

pub fn is_text(bytes: &[u8]) -> bool {
    let probe = &bytes[..bytes.len().min(8192)];
    !probe.contains(&0)
}
