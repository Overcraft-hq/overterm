//! Reads one 3D file for the app's preview: the file in, its triangles out
//! (`overterm_model3d::process`). Beside the app, and started by it alone.

#[global_allocator]
static MEMORY: overterm_model3d::process::Counted = overterm_model3d::process::Counted;

fn main() {
    overterm_model3d::process::run()
}
