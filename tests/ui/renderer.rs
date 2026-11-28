use logi_tray::ui::renderer::parse_polygon_path;

#[test]
fn parses_multi_figure_svg_polygon_paths() {
    let figures = parse_polygon_path("M1 2 L3.5 4.5 L5 6 Z M10 20 L30 40 Z");
    assert_eq!(figures.len(), 2);
    assert_eq!(figures[0], vec![(1.0, 2.0), (3.5, 4.5), (5.0, 6.0)]);
    assert_eq!(figures[1], vec![(10.0, 20.0), (30.0, 40.0)]);
}
