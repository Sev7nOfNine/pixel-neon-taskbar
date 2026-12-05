//! Writes a reference of the Windows XAML interfaces (their ids and method order) from the system's
//! own metadata. The helper's hand-written bindings (tap/src/xaml.rs) are checked against it.
//! Run: cargo run --release -- <out.rs>

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "xaml-reference.rs".into());
    let filters = [
        "Windows.Win32.UI.Xaml.Diagnostics.IXamlDiagnostics",
        "Windows.Win32.UI.Xaml.Diagnostics.IVisualTreeService",
        "Windows.Win32.UI.Xaml.Diagnostics.IVisualTreeServiceCallback",
        "Windows.Win32.UI.Xaml.Diagnostics.IVisualTreeServiceCallback2",
        "Windows.Win32.UI.Xaml.Diagnostics.VisualElement",
        "Windows.Win32.UI.Xaml.Diagnostics.ParentChildRelation",
        "Windows.Win32.System.WinRT.Xaml.IDesktopWindowXamlSourceNative",
        "Windows.UI.Xaml.IFrameworkElement",
        "Windows.UI.Xaml.IUIElement",
        "Windows.UI.Xaml.IDependencyObject",
        "Windows.UI.Xaml.Media.IBrush",
        "Windows.UI.Xaml.Controls.IBorder",
        "Windows.UI.Xaml.Controls.IPanel",
        "Windows.UI.Xaml.Controls.IControl",
        "Windows.UI.Xaml.Media.ISolidColorBrush",
        "Windows.UI.Xaml.Media.IAcrylicBrush",
        "Windows.UI.Xaml.Media.IAcrylicBrushFactory",
        "Windows.UI.Xaml.Media.IVisualTreeHelperStatics",
        "Windows.UI.Xaml.Shapes.IShape",
        "Windows.UI.Xaml.Hosting.IDesktopWindowXamlSource",
        "Windows.UI.Xaml.Hosting.IElementCompositionPreviewStatics",
    ];
    // windows-bindgen's own Windows metadata already carries Windows.UI.Xaml.
    let mut args: Vec<String> = vec![];
    args.extend(["--out".to_string(), out, "--config".into(), "implement".into(), "--filter".into()]);
    args.extend(filters.iter().map(|s| s.to_string()));
    match windows_bindgen::bindgen(args) {
        Ok(msg) => println!("{msg}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
