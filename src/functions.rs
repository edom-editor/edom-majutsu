//! What majutsu's buffers know that a user's code asks, exported to the registry (edom
//! decision 0184, docs/spec/packages/majutsu.md R31 to R33). majutsu.el's own function
//! names are not settled, so these are the package's: `edom-majutsu-...` (design §8.7). Each
//! answers at once from what the package already has; none runs jj.

use edom_api::{here, BufferId, Ed, Effect, Function, Value, WireError, BAD_INPUT};
use edom_vc::{vc_error, Vc, VcStateAccess};

use crate::kind::{jj_info, JjInfo, JjView};

/// Refuse arguments: these functions take none.
fn no_args(name: &str, args: &[Value]) -> Result<(), WireError> {
    match args.iter().any(|a| !a.is_nil()) {
        true => Err(WireError::new(
            BAD_INPUT,
            format!("{name} takes no arguments"),
        )),
        false => Ok(()),
    }
}

fn strs(names: &[String]) -> Value {
    Value::List(names.iter().cloned().map(Value::Str).collect())
}

/// What the log of the current buffer's workspace found when last read.
fn log_info(ed: &Ed, name: &str, buffer: BufferId) -> Result<JjInfo, WireError> {
    let repo = ed
        .vc_root(buffer, ".jj")
        .ok_or_else(|| vc_error(format!("{name}: not inside a jj repository")))?;
    ed.vc_ref()
        .views
        .values()
        .find(|v| v.repo == repo && v.kind.get::<JjView>() == Some(&JjView::Log))
        .map(|v| jj_info(&v.info).clone())
        .ok_or_else(|| {
            vc_error(format!(
                "{name}: the log of {} has not been read (majutsu-log reads it)",
                ed.abbreviate_path(&repo)
            ))
        })
}

pub(crate) fn define(ed: &mut Ed) -> Result<(), WireError> {
    ed.define_function(
        Function::new(
            "edom-majutsu-root",
            "The top of the jj workspace the current buffer is in, a directory name ending in \
             a slash, or nil outside one.",
            here!(),
        )
        .effect(Effect::Pure)
        .run(|ed, args| {
            no_args("edom-majutsu-root", args)?;
            let buffer = ed.current_buffer();
            Ok(match ed.vc_root(buffer, ".jj") {
                Some(root) => {
                    let mut text = root.to_string_lossy().into_owned();
                    if !text.ends_with('/') {
                        text.push('/');
                    }
                    Value::Str(text)
                }
                None => Value::nil(),
            })
        }),
    )?;
    ed.define_function(
        Function::new(
            "edom-majutsu-change-at-point",
            "The change the commands of the current jj buffer act on: the change of the line \
             point is on, the change a diff buffer shows, else \"@\" (the working copy); nil \
             outside a jj buffer.",
            here!(),
        )
        .effect(Effect::Pure)
        .run(|ed, args| {
            no_args("edom-majutsu-change-at-point", args)?;
            let buffer = ed.current_buffer();
            if ed.vc_kind_of::<JjView>(buffer).is_none() {
                return Ok(Value::nil());
            }
            Ok(Value::Str(crate::jj::rev_at_point(ed, buffer)?))
        }),
    )?;
    ed.define_function(
        Function::new(
            "edom-majutsu-bookmarks",
            "The local bookmarks of the current buffer's jj workspace, as its log last found \
             them.",
            here!(),
        )
        .effect(Effect::Pure)
        .run(|ed, args| {
            no_args("edom-majutsu-bookmarks", args)?;
            let buffer = ed.current_buffer();
            Ok(strs(
                &log_info(ed, "edom-majutsu-bookmarks", buffer)?.bookmarks,
            ))
        }),
    )?;
    Ok(())
}
