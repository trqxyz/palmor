//! Borders of tables in the collapsed borders model, where neighbours share one border:
//! <https://www.w3.org/TR/CSS22/tables.html#collapsing-borders>

use anyrender::{AntiAliasing, PaintScene};
use blitz_dom::CopyStyleGetters;
use blitz_dom::node::SpecialElementData;
use blitz_dom::{NodeId, TableContext};
use kurbo::{Cap, Line, Rect, Stroke};
use peniko::{Color, Fill};
use style::{computed_values::border_collapse::T as BorderCollapse, values::computed::BorderStyle};

use crate::{
    color::ToColorColor as _,
    render::{ElementCx, PhysicalTracks},
};

#[derive(Clone, Copy)]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

/// One border on a line of the grid
#[derive(Clone, Copy, PartialEq)]
struct Border {
    width: f64,
    style: BorderStyle,
    color: Color,
}

impl Border {
    fn strength(&self) -> (f64, u8) {
        (self.width, style_rank(self.style))
    }
}

/// The conflicting borders of one edge. Of equal ones the first that was added wins.
#[derive(Default)]
struct Conflict {
    winner: Option<Border>,
    hidden: bool,
}

impl Conflict {
    fn add(&mut self, border: Option<Border>) {
        let Some(border) = border else { return };
        if border.style == BorderStyle::Hidden {
            self.hidden = true;
        } else if border.style != BorderStyle::None && border.width > 0.0 {
            if self
                .winner
                .is_none_or(|old| border.strength() > old.strength())
            {
                self.winner = Some(border);
            }
        }
    }

    fn resolve(self) -> Option<Border> {
        self.winner
            .filter(|border| !self.hidden && border.color.components[3] > 0.0)
    }
}

fn style_rank(style: BorderStyle) -> u8 {
    match style {
        BorderStyle::Double => 8,
        BorderStyle::Solid => 7,
        BorderStyle::Dashed => 6,
        BorderStyle::Dotted => 5,
        BorderStyle::Ridge => 4,
        BorderStyle::Outset => 3,
        BorderStyle::Groove => 2,
        BorderStyle::Inset => 1,
        BorderStyle::None | BorderStyle::Hidden => 0,
    }
}

/// The cells of the rows that are painted, by their place in the grid (in physical order)
struct Grid<'a> {
    table: &'a TableContext,
    first_row: usize,
    columns: usize,
    cells: Vec<Option<NodeId>>,
}

impl Grid<'_> {
    fn cell(&self, row: Option<usize>, column: Option<usize>) -> Option<NodeId> {
        let column = column.filter(|column| *column < self.columns)?;
        let index = row?.checked_sub(self.first_row)? * self.columns + column;
        self.cells.get(index).copied().flatten()
    }
}

impl ElementCx<'_, '_> {
    fn collapsed_table(&self) -> Option<&TableContext> {
        match &self.element.special_data {
            SpecialElementData::TableRoot(table) => {
                Some(&**table).filter(|table| table.border_collapse == BorderCollapse::Collapse)
            }
            _ => None,
        }
    }

    pub(super) fn has_collapsed_borders(&self) -> bool {
        self.collapsed_table().is_some()
    }

    pub(crate) fn draw_collapsed_borders(&self, scene: &mut impl PaintScene) {
        let Some(table) = self.collapsed_table() else {
            return;
        };
        let grid_info = table.computed_grid_info.borrow();
        let Some(grid_info) = &*grid_info else {
            return;
        };
        let cols: Vec<_> = PhysicalTracks::from_tracks(&grid_info.columns)
            .iter()
            .collect();
        let rows: Vec<_> = PhysicalTracks::from_tracks(&grid_info.rows)
            .iter()
            .collect();
        let (Some(first_col), Some(last_col)) = (cols.first(), cols.last()) else {
            return;
        };
        let rtl = grid_info.columns.positions[0].start > first_col.start;

        // The borders are laid out as the gutters between the tracks, and as the border of
        // the table around them. Track positions are relative to the table's border box.
        let edge = table.style.border.map(|side| side.into_raw().value());
        let gutter = table.style.gap.height;
        let gutter = gutter.map_or(0.0, |gap| gap.into_raw().value() as f64);

        // Only the rows on the screen
        let (from, to) = self.visible_y_range();
        let near = gutter + edge.top.max(edge.bottom) as f64;
        let first_row = rows.partition_point(|row| (row.end as f64 + near) < from);
        let end_row = rows.partition_point(|row| (row.start as f64 - near) <= to);
        if first_row >= end_row {
            return;
        }
        // The line above the first row also depends on the row before it
        let first_known = first_row.saturating_sub(1);
        let last_known = (end_row + 1).min(rows.len());
        let mut grid = Grid {
            table,
            first_row: first_known,
            columns: cols.len(),
            cells: vec![None; (last_known - first_known) * cols.len()],
        };
        for cell in &table.cells {
            let top = cell.row as usize;
            let bottom = top + (cell.rowspan as usize).max(1);
            if bottom <= first_known || top >= last_known {
                continue;
            }
            for row in top.max(first_known)..bottom.min(last_known) {
                for column in cell.column..cell.column.saturating_add(cell.colspan) {
                    let column = column as usize;
                    if column >= cols.len() {
                        break;
                    }
                    let column = if rtl { cols.len() - 1 - column } else { column };
                    grid.cells[(row - first_known) * cols.len() + column] = Some(cell.node_id);
                }
            }
        }

        // Where the lines of the grid are: line 0 is before the first track
        let line = |tracks: &[taffy::Line<f32>], index: usize, before: f32, after: f32| {
            if index == 0 {
                (
                    tracks[0].start as f64 - before as f64,
                    tracks[0].start as f64,
                )
            } else if index == tracks.len() {
                let end = tracks[index - 1].end as f64;
                (end, end + after as f64)
            } else {
                (tracks[index - 1].end as f64, tracks[index].start as f64)
            }
        };
        let row_line = |index| line(&rows, index, edge.top, edge.bottom);
        let col_line = |index| line(&cols, index, edge.left, edge.right);

        let horizontal: Vec<Vec<Option<Border>>> = (first_row..=end_row)
            .map(|index| {
                (0..cols.len())
                    .map(|column| self.horizontal_border(&grid, index, rows.len(), column))
                    .collect()
            })
            .collect();

        // Inner borders are in the middle of their gutter, outer ones at the table's edge
        let at = |index: usize, last: usize| match index {
            0 => 0.0,
            _ if index == last => 1.0,
            _ => 0.5,
        };
        let left = first_col.start as f64 - edge.left as f64;
        let right = last_col.end as f64 + edge.right as f64;
        for (index, borders) in (first_row..=end_row).zip(&horizontal) {
            let (y0, y1) = row_line(index);
            // Neighbours that look the same are painted as one piece
            let mut column = 0;
            while column < cols.len() {
                let start = column;
                while column < cols.len() && borders[column] == borders[start] {
                    column += 1;
                }
                if let Some(border) = borders[start] {
                    let x0 = if start == 0 { left } else { col_line(start).0 };
                    let x1 = if column == cols.len() {
                        right
                    } else {
                        col_line(column).1
                    };
                    self.draw_grid_line(
                        scene,
                        border,
                        (x0, x1),
                        (y0, y1),
                        true,
                        at(index, rows.len()),
                    );
                }
            }
        }

        for index in 0..=cols.len() {
            let (x0, x1) = col_line(index);
            // Whether a horizontal border that is not weaker takes the corner
            let covered = |line: usize, by: Border| {
                let borders = &horizontal[line - first_row];
                [index.checked_sub(1), Some(index)]
                    .into_iter()
                    .filter_map(|column| borders.get(column?).copied().flatten())
                    .any(|border| border.strength() >= by.strength())
            };
            let mut row = first_row;
            while row < end_row {
                let Some(border) = self.vertical_border(&grid, row, index, cols.len()) else {
                    row += 1;
                    continue;
                };
                let y0 = if !covered(row, border) {
                    row_line(row).0
                } else {
                    rows[row].start as f64
                };
                row += 1;
                while row < end_row
                    && !covered(row, border)
                    && self.vertical_border(&grid, row, index, cols.len()) == Some(border)
                {
                    row += 1;
                }
                let y1 = if covered(row, border) {
                    rows[row - 1].end as f64
                } else {
                    row_line(row).1
                };
                self.draw_grid_line(
                    scene,
                    border,
                    (x0, x1),
                    (y0, y1),
                    false,
                    at(index, cols.len()),
                );
            }
        }
    }

    /// The part of the element that is on the screen, in its own unscaled coordinates
    fn visible_y_range(&self) -> (f64, f64) {
        let [_, b, c, d, _, f] = self.transform.as_coeffs();
        if b != 0.0 || c != 0.0 || d <= 0.0 {
            return (f64::NEG_INFINITY, f64::INFINITY);
        }
        let at = |y: f64| (y - f) / d / self.scale;
        let top = self.context.initial_y;
        (at(top), at(top + self.context.height as f64))
    }

    fn border_of(&self, node_id: Option<NodeId>, side: Side) -> Option<Border> {
        let node = self.context.dom.get_node(node_id?)?;
        let styles = node.primary_styles()?;
        let border = styles.get_border();
        let (width, style, color) = match side {
            Side::Top => (
                border.border_top_width.0,
                border.border_top_style,
                &border.border_top_color,
            ),
            Side::Right => (
                border.border_right_width.0,
                border.border_right_style,
                &border.border_right_color,
            ),
            Side::Bottom => (
                border.border_bottom_width.0,
                border.border_bottom_style,
                &border.border_bottom_color,
            ),
            Side::Left => (
                border.border_left_width.0,
                border.border_left_style,
                &border.border_left_color,
            ),
        };
        if style == BorderStyle::None {
            return None;
        }
        Some(Border {
            width: width.to_f64_px(),
            style,
            color: color
                .resolve_to_absolute(&styles.clone_color())
                .as_srgb_color(),
        })
    }

    /// The border above row `line`, or below the last row
    fn horizontal_border(
        &self,
        grid: &Grid<'_>,
        line: usize,
        rows: usize,
        column: usize,
    ) -> Option<Border> {
        let (above, below) = (line.checked_sub(1), Some(line).filter(|line| *line < rows));
        let cells = (
            grid.cell(above, Some(column)),
            grid.cell(below, Some(column)),
        );
        if cells.0.is_some() && cells.0 == cells.1 {
            return None;
        }
        let row = |index: Option<usize>| grid.table.rows.get(index?);
        let (above, below) = (row(above), row(below));
        let groups = (above.and_then(|r| r.group), below.and_then(|r| r.group));

        let mut conflict = Conflict::default();
        conflict.add(self.border_of(cells.0, Side::Bottom));
        conflict.add(self.border_of(cells.1, Side::Top));
        conflict.add(self.border_of(above.map(|r| r.node_id), Side::Bottom));
        conflict.add(self.border_of(below.map(|r| r.node_id), Side::Top));
        if groups.0 != groups.1 {
            conflict.add(self.border_of(groups.0, Side::Bottom));
            conflict.add(self.border_of(groups.1, Side::Top));
        }
        if line == 0 {
            conflict.add(self.border_of(Some(self.node.id), Side::Top));
        } else if line == rows {
            conflict.add(self.border_of(Some(self.node.id), Side::Bottom));
        }
        conflict.resolve()
    }

    /// The border to the left of column `line`, or to the right of the last one
    fn vertical_border(
        &self,
        grid: &Grid<'_>,
        row: usize,
        line: usize,
        columns: usize,
    ) -> Option<Border> {
        let cells = (
            grid.cell(Some(row), line.checked_sub(1)),
            grid.cell(Some(row), Some(line)),
        );
        if cells.0.is_some() && cells.0 == cells.1 {
            return None;
        }
        let mut conflict = Conflict::default();
        conflict.add(self.border_of(cells.0, Side::Right));
        conflict.add(self.border_of(cells.1, Side::Left));
        let outer = match line {
            0 => Some(Side::Left),
            _ if line == columns => Some(Side::Right),
            _ => None,
        };
        if let Some(side) = outer {
            let row = grid.table.rows.get(row);
            conflict.add(self.border_of(row.map(|r| r.node_id), side));
            conflict.add(self.border_of(row.and_then(|r| r.group), side));
            conflict.add(self.border_of(Some(self.node.id), side));
        }
        conflict.resolve()
    }

    /// Paint one border. `align` says where in its gutter: 0 is the start and 1 the end
    fn draw_grid_line(
        &self,
        scene: &mut impl PaintScene,
        border: Border,
        x: (f64, f64),
        y: (f64, f64),
        horizontal: bool,
        align: f64,
    ) {
        let across = if horizontal { y } else { x };
        let width = border.width.min(across.1 - across.0);
        if width <= 0.0 {
            return;
        }
        let start = across.0 + ((across.1 - across.0 - width) * align).floor();
        // On whole pixels, so that thin lines stay sharp
        let width = (width * self.scale).round().max(1.0);
        let start = (start * self.scale).round();
        let along = if horizontal { x } else { y };
        let along = (
            (along.0 * self.scale).round(),
            (along.1 * self.scale).round(),
        );
        let mut fill = |start: f64, width: f64| {
            let rect = if horizontal {
                Rect::new(along.0, start, along.1, start + width)
            } else {
                Rect::new(start, along.0, start + width, along.1)
            };
            scene.fill(
                Fill::NonZero,
                self.transform,
                border.color,
                None,
                &rect,
                AntiAliasing::Enabled,
            );
        };
        match border.style {
            BorderStyle::Double if width >= 3.0 => {
                let third = (width / 3.0).round();
                fill(start, third);
                fill(start + width - third, third);
            }
            BorderStyle::Dashed | BorderStyle::Dotted => {
                let middle = start + width / 2.0;
                let line = if horizontal {
                    Line::new((along.0, middle), (along.1, middle))
                } else {
                    Line::new((middle, along.0), (middle, along.1))
                };
                let dash = if border.style == BorderStyle::Dotted {
                    width
                } else {
                    width * if width < 3.0 { 3.0 } else { 2.0 }
                };
                let stroke = Stroke::new(width)
                    .with_caps(Cap::Butt)
                    .with_dashes(0.0, [dash, dash]);
                scene.stroke(
                    &stroke,
                    self.transform,
                    border.color,
                    None,
                    &line,
                    AntiAliasing::Enabled,
                );
            }
            _ => fill(start, width),
        }
    }
}
