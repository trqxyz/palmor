use blitz_traits::node_id::NodeId;
use std::{range, sync::Arc};
use style::logical_geometry::WritingMode;
use style::properties::ComputedValues;
use stylo_taffy::CopyStyleGetters;

use atomic_refcell::AtomicRefCell;
use markup5ever::local_name;
use style::typed_om::NumericBaseType;
use style::values::computed::calc::CalcPercentageLeaf;
use style::values::computed::length_percentage::{
    CalcLengthPercentage, CalcNode, ComputedLeaf, Unpacked as UnpackedLengthPercentage,
};
use style::values::computed::{Length, LengthPercentage};
use style::values::generics::Optional;
use style::values::specified::box_::{DisplayInside, DisplayOutside};
use style::values::specified::table::CaptionSide;
use style::{
    Atom, computed_values::border_collapse::T as BorderCollapse,
    computed_values::table_layout::T as TableLayout, values::computed::BorderStyle,
};
use style_traits::values::specified::AllowedNumericType;
use taffy::{
    CalcHandle, DetailedGridInfo, LayoutPartialTree as _, MaybeResolve, ResolveOrZero, RunMode,
    TrackSizingFunction, style_helpers,
};

use crate::layout::LayoutPassState;
use crate::node::SpecialElementData;
use crate::{BaseDocument, taffy_node_id};

use super::construct::create_anonymous_box;
use super::damage::{CONSTRUCT_BOX, CONSTRUCT_DESCENDENT, CONSTRUCT_FC};
use super::resolve_calc_value;

pub struct TableTreeWrapper<'a, 'doc> {
    pub(crate) doc: &'a mut LayoutPassState<'doc>,
    pub(crate) ctx: Arc<TableContext>,
    /// The table's style with column widths from the automatic table layout
    /// algorithm, when they could be computed (see [`Self::auto_layout_style`]).
    pub(crate) style_override: Option<taffy::Style<Atom>>,
}

impl TableTreeWrapper<'_, '_> {
    /// The table's style with its columns set to the widths the automatic table
    /// layout algorithm gives them, for a table laid out at a definite width.
    ///
    /// Taffy sizes `auto` grid tracks by handing free space out equally, so
    /// narrow columns (a quantity, a unit) reach their max-content width while a
    /// column of long text stays narrow and its rows grow tall. Browsers hand
    /// space out in proportion to each column's max-content width instead, and
    /// honour percentage widths on cells. This follows Blink's table layout
    /// (see [`distribute_auto_table_width`]).
    ///
    /// A table whose specified width is less than its columns' min-content
    /// widths is widened to them, as in browsers: also during intrinsic sizing,
    /// so that a float or a cell holding the table makes room for it. During
    /// intrinsic sizing an auto-width table is as wide as its columns' min- or
    /// max-content widths. A cell's own `width` sets its column's width but
    /// not its min-content width, so a nested table of fixed-width cells still
    /// shrinks to fit its container.
    ///
    /// Returns `None` (keeping Taffy's sizing) for fixed-layout tables or for
    /// `<col>` sizes other than auto and lengths.
    pub(crate) fn auto_layout_style(
        &mut self,
        inputs: taffy::LayoutInput,
    ) -> Option<taffy::Style<Atom>> {
        if self.ctx.is_fixed || self.ctx.cells.is_empty() {
            return None;
        }
        let style = &self.ctx.style;
        // During intrinsic sizing (min- or max-content), a table without a
        // specified length is as wide as its columns' min- or max-content
        // widths in the table algorithm. Taffy's would differ: a column with a
        // fixed width would not shrink below it.
        let (available_width, intrinsic) =
            match (inputs.available_space.width, inputs.known_dimensions.width) {
                (_, Some(width)) | (taffy::AvailableSpace::Definite(width), None) => (width, None),
                (space, None) => (0.0, Some(space)),
            };
        let has_length_width = style.size.width.tag() == taffy::CompactLength::LENGTH_TAG;
        let taffy::GridTemplate::Tracks(tracks) = &style.grid_template_columns else {
            return None;
        };
        let n = tracks.len();
        if n == 0 {
            return None;
        }
        let mut columns: Vec<ColumnWidth> = Vec::with_capacity(n);
        // `min-width` of the `<col>`s
        let mut floors: Vec<f32> = Vec::with_capacity(n);
        for track in tracks.iter() {
            let taffy::GridTemplateComponent::Single(track) = track else {
                return None;
            };
            let floor = track.min.into_raw();
            floors.push(
                if track.max.is_auto() && floor.tag() == taffy::CompactLength::LENGTH_TAG {
                    floor.value()
                } else {
                    0.0
                },
            );
            let max = track.max.into_raw();
            columns.push(match max.tag() {
                taffy::CompactLength::LENGTH_TAG => ColumnWidth::Fixed(max.value()),
                taffy::CompactLength::AUTO_TAG => ColumnWidth::Auto,
                _ => return None,
            });
        }
        let parent_width = inputs.parent_size.width;
        let padding = style
            .padding
            .resolve_or_zero(parent_width, resolve_calc_value);
        let border = style
            .border
            .resolve_or_zero(parent_width, resolve_calc_value);
        let gap = style
            .gap
            .width
            .resolve_or_zero(parent_width, resolve_calc_value);
        let extras = padding.left + padding.right + border.left + border.right;
        let gaps = gap * (n - 1) as f32;
        // The table's border-box width if it is known or specified; otherwise
        // (`width: auto`) it is clamped to the columns' content widths below.
        let specified = inputs.known_dimensions.width.or_else(|| {
            if intrinsic.is_some() && !has_length_width {
                return None;
            }
            let width = style
                .size
                .width
                .maybe_resolve(parent_width, resolve_calc_value)?;
            Some(match style.box_sizing {
                taffy::BoxSizing::ContentBox => width + extras,
                taffy::BoxSizing::BorderBox => width,
            })
        });

        let content_width = |size: taffy::LengthPercentageAuto| {
            let width = size.maybe_resolve(parent_width, resolve_calc_value)?;
            Some(match style.box_sizing {
                taffy::BoxSizing::ContentBox => width - gaps,
                taffy::BoxSizing::BorderBox => width - extras - gaps,
            })
        };
        let max_width = content_width(style.max_size.width);
        let min_width = content_width(style.min_size.width);

        // Min- and max-content widths of the columns, from the cells that span
        // one column; then widened for the cells that span several.
        let mut min = vec![0.0f32; n];
        let mut max = vec![0.0f32; n];
        let mut spanning = Vec::new();
        for index in 0..self.ctx.cells.len() {
            let cell = &self.ctx.cells[index];
            let (column, colspan, width) =
                (cell.column as usize, cell.colspan as usize, cell.width);
            if column >= n {
                continue;
            }
            let mut measure = |space: taffy::AvailableSpace| {
                self.compute_child_layout(
                    index.into(),
                    taffy::LayoutInput {
                        known_dimensions: taffy::Size::NONE,
                        known_dimensions_are_definite: taffy::Size {
                            width: true,
                            height: true,
                        },
                        parent_size: taffy::Size::NONE,
                        available_space: taffy::Size {
                            width: space,
                            height: taffy::AvailableSpace::MaxContent,
                        },
                        // A cell's `width` sets its column's width, not its
                        // min-content width: measure the content alone.
                        sizing_mode: taffy::SizingMode::ContentSize,
                        axis: taffy::RequestedAxis::Horizontal,
                        run_mode: taffy::RunMode::ComputeSize,
                        vertical_margins_are_collapsible: taffy::Line::FALSE,
                    },
                )
                .size
                .width
            };
            let cell_min = measure(taffy::AvailableSpace::MinContent);
            let cell_max = measure(taffy::AvailableSpace::MaxContent).max(cell_min);
            let colspan = colspan.min(n - column);
            if colspan == 1 {
                min[column] = min[column].max(cell_min);
                max[column] = max[column].max(cell_max);
                columns[column] = columns[column].with_cell(width);
            } else {
                spanning.push((column, colspan, cell_min, cell_max));
            }
        }
        // A spanning cell wider than its columns widens them in proportion to
        // their widths (equally if they are empty).
        let widen = |sizes: &mut [f32], wanted: f32, colspan: usize| {
            let current: f32 = sizes.iter().sum::<f32>() + gap * (colspan - 1) as f32;
            let extra = wanted - current;
            if extra > 0.0 {
                let total: f32 = sizes.iter().sum();
                for size in sizes.iter_mut() {
                    let share = if total > 0.0 {
                        *size / total
                    } else {
                        1.0 / colspan as f32
                    };
                    *size += extra * share;
                }
            }
        };
        for (column, colspan, cell_min, cell_max) in spanning {
            let range = column..column + colspan;
            widen(&mut min[range.clone()], cell_min, colspan);
            widen(&mut max[range], cell_max, colspan);
        }
        for (min, &floor) in min.iter_mut().zip(&floors) {
            *min = min.max(floor);
        }
        for ((max, &min), column) in max.iter_mut().zip(&min).zip(&columns) {
            *max = match *column {
                ColumnWidth::Fixed(f) => min.max(f),
                _ => max.max(min),
            };
        }
        let sum_min: f32 = min.iter().sum();
        // Percentage columns widen a table without a specified width so that each gets its
        // share with its max-content width in it.
        let wanted = percent_max_width(&max, &columns);
        let mut available = match (specified, intrinsic) {
            (Some(width), _) => width - extras - gaps,
            (None, Some(taffy::AvailableSpace::MinContent)) => sum_min,
            (None, Some(_)) => {
                if wanted.is_finite() {
                    wanted
                } else {
                    max.iter().sum()
                }
            }
            (None, None) => (available_width - extras - gaps).min(wanted).max(sum_min),
        };
        // The table's `min-width` and `max-width`, unless the parent has fixed its width
        if inputs.known_dimensions.width.is_none() {
            if let Some(max_width) = max_width {
                available = available.min(max_width);
            }
            if let Some(min_width) = min_width {
                available = available.max(min_width);
            }
        }
        let mut style = self.ctx.style.clone();
        if available + 0.01 < sum_min {
            // Narrower than its columns' min-content widths: browsers widen
            // the table, over its `width` and `max-width`. A width the parent
            // has already fixed is kept (the content overflows).
            if inputs.known_dimensions.width.is_some() {
                return None;
            }
            available = sum_min;
            let border_box = sum_min + gaps + extras;
            let width = match style.box_sizing {
                taffy::BoxSizing::ContentBox => border_box - extras,
                taffy::BoxSizing::BorderBox => border_box,
            };
            style.size.width = style_helpers::length(width);
            style.min_size.width = style_helpers::length(width);
            style.max_size.width = style_helpers::auto();
        }
        let widths =
            distribute_auto_table_width(available, &min, &max, &columns, specified.is_some());
        style.grid_template_columns = widths.into_iter().map(style_helpers::length).collect();
        Some(style)
    }
}

/// The width a table without a specified width wants for its columns' content (the
/// spacing between them left out), as Blink's automatic table layout
/// (`TableLayoutAlgorithmAuto::CalcEffectiveLogicalWidth`) has it: the largest of the
/// columns' summed max-content widths, each percentage column's max-content width over
/// its percentage, and the other columns' summed max-content widths over the percentage
/// left to them. Percentages are taken in column order and cut where they pass 100% in
/// total. Infinite when a column with content gets no percentage left (the table then
/// takes all the width it is offered).
fn percent_max_width(max: &[f32], columns: &[ColumnWidth]) -> f32 {
    let mut wanted: f32 = max.iter().sum();
    let mut percent_left = 1.0f32;
    let mut other_max = 0.0f32;
    let mut has_percent = false;
    for (&max, column) in max.iter().zip(columns) {
        match *column {
            ColumnWidth::Percent(p) => {
                has_percent = true;
                let p = p.min(percent_left).max(0.0);
                percent_left -= p;
                if max > 0.0 {
                    wanted = wanted.max(if p > 0.0 { max / p } else { f32::INFINITY });
                }
            }
            _ => other_max += max,
        }
    }
    if has_percent && other_max > 0.0 {
        wanted = wanted.max(if percent_left > 0.0 {
            other_max / percent_left
        } else {
            f32::INFINITY
        });
    }
    wanted
}

/// A column's width in the automatic table layout algorithm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColumnWidth {
    Auto,
    /// A border-box length
    Fixed(f32),
    /// A fraction (0 to 1) of the table's content width
    Percent(f32),
}

impl ColumnWidth {
    /// The column's width once a cell with `cell` width is in it: percentages
    /// win over lengths, and the larger of two of a kind wins.
    fn with_cell(self, cell: ColumnWidth) -> ColumnWidth {
        use ColumnWidth::*;
        match (self, cell) {
            (Percent(a), Percent(b)) => Percent(a.max(b)),
            (Percent(_), _) => self,
            (_, Percent(_)) => cell,
            (Fixed(a), Fixed(b)) => Fixed(a.max(b)),
            (Fixed(_), Auto) => self,
            (Auto, _) => cell,
        }
    }
}

/// The column widths Blink's table layout (`DistributeInlineSizeToComputedInlineSizeAuto`)
/// gives a table `available` wide (its content width less the spacing between
/// columns), following CSS Tables 3's width distribution: four guesses, each
/// at least as wide as the one before:
///
/// 1. min: every column at its min-content width;
/// 2. percentage: percentage columns at their share of the table;
/// 3. specified: fixed columns at their width as well;
/// 4. max: auto columns at their max-content width as well.
///
/// Between two guesses the columns that change grow from the narrower guess to
/// the wider one, in proportion to how much they grow: an auto column of long
/// text and a short one both get the same fraction of the way from their
/// min-content to their max-content width. Above the max guess, auto columns
/// share what is left in proportion to their max-content width; without auto
/// columns, fixed columns in a table with a specified width do, in
/// proportion to their width; otherwise percentage columns, in proportion to
/// their percentage. `constrained` says whether the table has a specified
/// width.
fn distribute_auto_table_width(
    available: f32,
    min: &[f32],
    max: &[f32],
    columns: &[ColumnWidth],
    constrained: bool,
) -> Vec<f32> {
    // Percentages beyond 100% in total are cut from the last columns.
    let mut percent_left = 1.0f32;
    let percent: Vec<Option<f32>> = columns
        .iter()
        .map(|column| match *column {
            ColumnWidth::Percent(p) => {
                let p = p.min(percent_left).max(0.0);
                percent_left -= p;
                Some(p)
            }
            _ => None,
        })
        .collect();
    let is_fixed = |c: usize| matches!(columns[c], ColumnWidth::Fixed(_));
    // A fixed column's max-content width is its width (at least its
    // min-content width), whatever its content.
    let max: Vec<f32> = (0..min.len())
        .map(|c| match columns[c] {
            ColumnWidth::Fixed(f) => min[c].max(f),
            _ => max[c],
        })
        .collect();
    let max = &max[..];
    let target = available.max(min.iter().sum());
    let percent_width = |c: usize, p: f32| min[c].max(p * target);

    let n = min.len();
    let (mut min_guess, mut percent_guess, mut specified_guess, mut max_guess) =
        (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut percent_count, mut fixed_count, mut auto_count) = (0usize, 0usize, 0usize);
    let (mut total_percent, mut fixed_sum, mut auto_sum) = (0.0f32, 0.0f32, 0.0f32);
    for c in 0..n {
        min_guess += min[c];
        if let Some(p) = percent[c] {
            let w = percent_width(c, p);
            percent_guess += w;
            specified_guess += w;
            max_guess += w;
            percent_count += 1;
            total_percent += p;
        } else if is_fixed(c) {
            percent_guess += min[c];
            specified_guess += max[c];
            max_guess += max[c];
            fixed_count += 1;
            fixed_sum += max[c];
        } else {
            percent_guess += min[c];
            specified_guess += min[c];
            max_guess += max[c];
            auto_count += 1;
            auto_sum += max[c];
        }
    }

    let is_percent = |c: usize| percent[c].is_some();
    let is_auto = |c: usize| !is_percent(c) && !is_fixed(c);
    let percent_of = |c: usize| percent[c].map_or(min[c], |p| percent_width(c, p));
    // Each column's width in the guesses after the min guess.
    let percent_widths: Vec<f32> = (0..n).map(percent_of).collect();
    let specified_widths: Vec<f32> = (0..n)
        .map(|c| {
            if is_fixed(c) {
                max[c]
            } else {
                percent_widths[c]
            }
        })
        .collect();
    let max_widths: Vec<f32> = (0..n)
        .map(|c| {
            if is_auto(c) {
                max[c]
            } else {
                specified_widths[c]
            }
        })
        .collect();
    // Between guesses `from` and `to`, the `count` columns of `kind` share
    // `space` in proportion to how much they grow.
    let between =
        |from: &[f32], to: &[f32], kind: &dyn Fn(usize) -> bool, count: usize, space: f32| {
            let increase: f32 = (0..n).filter(|&c| kind(c)).map(|c| to[c] - from[c]).sum();
            (0..n)
                .map(|c| match () {
                    _ if !kind(c) => to[c],
                    _ if increase > 0.0 => from[c] + space * (to[c] - from[c]) / increase,
                    _ => from[c] + space / count as f32,
                })
                .collect::<Vec<f32>>()
        };

    if target <= min_guess {
        min.to_vec()
    } else if target <= percent_guess {
        between(
            min,
            &percent_widths,
            &is_percent,
            percent_count,
            target - min_guess,
        )
    } else if target <= specified_guess {
        between(
            &percent_widths,
            &specified_widths,
            &is_fixed,
            fixed_count,
            target - percent_guess,
        )
    } else if target <= max_guess {
        between(
            &specified_widths,
            &max_widths,
            &is_auto,
            auto_count,
            target - specified_guess,
        )
    } else {
        let space = target - max_guess;
        let share = |weight: f32, sum: f32, count: usize| {
            if sum > 0.0 {
                space * weight / sum
            } else {
                space / count as f32
            }
        };
        (0..n)
            .map(|c| {
                let base = if is_percent(c) { percent_of(c) } else { max[c] };
                base + if auto_count > 0 {
                    if is_auto(c) {
                        share(max[c], auto_sum, auto_count)
                    } else {
                        0.0
                    }
                } else if fixed_count > 0 && constrained {
                    if is_fixed(c) {
                        share(max[c], fixed_sum, fixed_count)
                    } else {
                        0.0
                    }
                } else if percent_count > 0 {
                    match percent[c] {
                        Some(p) => share(p, total_percent, percent_count),
                        None => 0.0,
                    }
                } else {
                    0.0
                }
            })
            .collect()
    }
}

// Deliberately not `Clone`: `style` may hold raw pointers into `calc_values`.
#[derive(Debug)]
pub struct TableContext {
    pub style: taffy::Style<Atom>,
    pub cells: Vec<TableCell>,
    /// Absolutely positioned descendants of the table's row groups and rows (and of the
    /// table itself). They take no part in the table grid.
    pub oof_children: Vec<(NodeId, taffy::Position)>,
    pub captions: Vec<(NodeId, CaptionSide)>,
    /// The space above and below the grid that the captions take
    pub caption_space: AtomicRefCell<(f32, f32)>,
    pub rows: Vec<TableRow>,
    pub columns: Vec<TableColumn>,
    pub computed_grid_info: AtomicRefCell<Option<DetailedGridInfo<Atom>>>,
    pub border_collapse: BorderCollapse,
    /// Whether the table uses the fixed table layout algorithm
    pub is_fixed: bool,
    /// Backing storage for `calc()` track sizes synthesised by the table layout code.
    /// Taffy stores calc values as raw pointers, so these must outlive the `style`.
    #[allow(dead_code)]
    calc_values: Vec<LengthPercentage>,
}

// #[derive(Debug, Clone, Eq, PartialEq)]
// pub enum TableItemKind {
//     Row,
//     Cell,
// }

#[derive(Debug, Clone)]
pub struct TableCell {
    // kind: TableItemKind,
    pub node_id: NodeId,
    /// Index (into `TableContext::rows`) of the row the cell originates in
    pub row: u16,
    /// Index of the column the cell originates in
    pub column: u16,
    /// The number of columns the cell spans
    pub colspan: u16,
    /// The number of rows the cell spans, which may reach past the last row
    pub rowspan: u16,
    /// The cell's specified width (border-box lengths and percentages)
    pub width: ColumnWidth,
    style: taffy::Style<Atom>,
}

/// Tracks the current column position while walking the table's cells, so that
/// cells are assigned the same columns Taffy's dense auto-placement will give them
/// (skipping columns still occupied by rowspan cells from earlier rows).
#[derive(Debug, Default)]
struct ColumnCursor {
    /// The column the next cell in the current row will be placed in
    col: u16,
    /// The total number of columns seen so far
    num_columns: u16,
    /// For each column, the number of further rows it is occupied by a rowspan cell
    rowspans: Vec<u16>,
}

impl ColumnCursor {
    fn start_row(&mut self) {
        self.col = 0;
        for remaining in self.rowspans.iter_mut() {
            *remaining = remaining.saturating_sub(1);
        }
    }

    /// Advance past occupied columns, returning the column of the next cell
    fn next_free(&mut self) -> u16 {
        while self.rowspans.get(self.col as usize).is_some_and(|r| *r > 0) {
            self.col += 1;
        }
        self.col
    }

    fn place(&mut self, colspan: u16, rowspan: u16) {
        let end = self.col + colspan;
        if self.rowspans.len() < end as usize {
            self.rowspans.resize(end as usize, 0);
        }
        for remaining in &mut self.rowspans[self.col as usize..end as usize] {
            // The next row takes off one
            *remaining = rowspan;
        }
        self.col = end;
        self.num_columns = self.num_columns.max(end);
    }
}

#[derive(Debug, Clone)]
pub struct TableColumn {
    pub node_id: NodeId,
    /// The column group (if any) that contains the column
    pub group: Option<NodeId>,
}

#[derive(Debug, Clone)]
pub struct TableRow {
    // kind: TableItemKind,
    pub node_id: NodeId,
    /// The row group (if any) that contains the row
    pub group: Option<NodeId>,
    /// The row's specified `height`, if it is a length
    pub height: Option<f32>,
    /// Whether the row or any cell originating in it (and spanning only this row) has a
    /// specified length `height`. Such rows do not receive excess table height when there
    /// are unconstrained rows to receive it instead.
    pub is_constrained: bool,
}

/// The used width of one border side: border widths are not adjusted for
/// border-style in computed styles, so a border with `none`/`hidden` style
/// must be treated as zero-width.
/// The writing mode the table's grid runs in (the table's own)
#[cfg_attr(not(feature = "writing-mode"), allow(unused_variables))]
fn table_wm(doc: &BaseDocument, table_root_node_id: NodeId) -> WritingMode {
    #[cfg(feature = "writing-mode")]
    {
        if doc.try_root_element().map(|root| root.id) == Some(table_root_node_id) {
            doc.root_layout_wm(table_root_node_id)
        } else {
            doc.nodes[table_root_node_id].writing_mode()
        }
    }
    #[cfg(not(feature = "writing-mode"))]
    {
        WritingMode::empty()
    }
}

/// Convert a table part's style into the table's writing mode
fn table_taffy_style(style: &ComputedValues, table_wm: WritingMode) -> taffy::Style<Atom> {
    stylo_taffy::to_taffy_style_in(style, table_wm)
}

fn side_width(width: app_units::Au, style: BorderStyle) -> f32 {
    if style.none_or_hidden() {
        0.0
    } else {
        width.to_f32_px()
    }
}

/// Build a `calc(<percent> + <length>)` track sizing function. The calc value is
/// boxed and stored in `calc_values` so that the raw pointer Taffy holds stays valid.
fn percent_plus_length(
    calc_values: &mut Vec<LengthPercentage>,
    percent: f32,
    length: f32,
) -> TrackSizingFunction {
    let node = CalcNode::Sum(
        vec![
            CalcNode::Leaf(ComputedLeaf::Percentage(CalcPercentageLeaf::new(
                percent,
                Optional::Some(NumericBaseType::Length),
            ))),
            CalcNode::Leaf(ComputedLeaf::Length(Length::new(length))),
        ]
        .into(),
    );
    let value = LengthPercentage::new_calc(node, AllowedNumericType::NonNegative);
    let dim = match value.unpack() {
        UnpackedLengthPercentage::Calc(calc) => {
            let ptr = calc as *const CalcLengthPercentage as *const ();
            // SAFETY: the pointer targets the heap allocation owned by `value`, which
            // is kept alive by `calc_values` for as long as the TableContext exists.
            unsafe {
                taffy::Dimension::from_raw(taffy::CompactLength::calc(CalcHandle::from_ptr(ptr)))
            }
        }
        UnpackedLengthPercentage::Length(len) => style_helpers::length(len.px()),
        UnpackedLengthPercentage::Percentage(p) => style_helpers::percent(p.0),
    };
    calc_values.push(value);
    dim.into()
}

/// A table is never shorter than its rows (CSS 2.1 §17.5.3): its `height`
/// (capped by a length `max-height`) is a minimum, and `max-height` can't make
/// it shorter than its content.
fn table_height_is_a_minimum(style: &mut taffy::Style<Atom>) {
    use taffy::CompactLength;
    let height = style.size.height.into_raw();
    let max = style.max_size.height.into_raw();
    let min = style.min_size.height.into_raw();
    // Keywords such as `stretch` are not valid minimum heights, leave them alone
    let is_length = matches!(
        height.tag(),
        CompactLength::LENGTH_TAG | CompactLength::PERCENT_TAG
    ) || height.is_plain_calc();
    if height.tag() != CompactLength::AUTO_TAG && !is_length {
        return;
    }
    if is_length {
        let mut floor = height;
        if height.tag() == CompactLength::LENGTH_TAG && max.tag() == CompactLength::LENGTH_TAG {
            floor = CompactLength::length(height.value().min(max.value()));
        }
        let floor = if min.tag() == CompactLength::AUTO_TAG {
            Some(floor)
        } else if min.tag() == CompactLength::LENGTH_TAG && floor.tag() == CompactLength::LENGTH_TAG
        {
            Some(CompactLength::length(min.value().max(floor.value())))
        } else {
            None
        };
        if let Some(floor) = floor {
            // SAFETY: `floor` is a length, percentage or calc() taken from a
            // `height`, all of which are valid min-heights
            style.min_size.height = unsafe { taffy::LengthPercentageAuto::from_raw(floor) };
        }
        style.size.height = taffy::Dimension::auto();
    }
    style.max_size.height = taffy::LengthPercentageAuto::auto();
}

pub(crate) fn build_table_context(
    doc: &mut BaseDocument,
    table_root_node_id: NodeId,
) -> (TableContext, Vec<NodeId>, Vec<NodeId>) {
    let mut cells: Vec<TableCell> = Vec::new();
    let mut oof_children: Vec<(NodeId, taffy::Position)> = Vec::new();
    let mut captions: Vec<(NodeId, CaptionSide)> = Vec::new();
    let mut rows: Vec<TableRow> = Vec::new();
    let mut row = 0u16;
    let mut cursor = ColumnCursor::default();
    let mut anonymous = AnonymousCells {
        table_id: table_root_node_id,
        open_cell: None,
        is_in_row: false,
        boxes: Vec::new(),
    };

    let wm = table_wm(doc, table_root_node_id);
    let root_node = &mut doc.nodes[table_root_node_id];

    let children = std::mem::take(&mut root_node.children);

    let Some(stylo_styles) = root_node.primary_styles() else {
        panic!("Ignoring table because it has no styles");
    };

    let mut style = table_taffy_style(&stylo_styles, wm);
    style.item_is_table = true;
    table_height_is_a_minimum(&mut style);
    // Use `dense` row-flow so that each cell scans the row from its
    // leftmost column for the first free track. Without `dense`,
    // `place_definite_secondary_axis_item` keeps a per-item secondary
    // cursor across rows, which means cells in later rows do not
    // backfill columns freed up by rowspan cells from earlier rows.
    style.grid_auto_flow = taffy::GridAutoFlow::RowDense;
    style.grid_auto_columns = Vec::new();
    style.grid_auto_rows = Vec::new();

    // The fixed table layout algorithm only applies when the table has a non-auto width
    let is_fixed = match stylo_styles.clone_table_layout() {
        TableLayout::Fixed => !style.size.width.is_auto(),
        TableLayout::Auto => false,
    };

    let border_collapse = stylo_styles.clone_border_collapse();
    let border_spacing = stylo_styles.clone_border_spacing().0;

    drop(stylo_styles);

    let mut columns: Vec<TableColumn> = Vec::new();
    let mut column_sizes: Vec<taffy::TrackSizingFunction> = Vec::new();
    for child_id in children.iter().copied() {
        collect_columns(doc, child_id, wm, &mut columns, &mut column_sizes);
    }
    // Percentage column widths only take effect in the fixed table layout algorithm
    if !is_fixed {
        for column in column_sizes.iter_mut() {
            if column.max.into_raw().tag() == taffy::CompactLength::PERCENT_TAG {
                *column = style_helpers::auto();
            }
        }
    }
    // Percentage widths set on first-row cells: (column index, percentage, padding + border)
    let mut percent_columns: Vec<(u16, f32, f32)> = Vec::new();
    let mut calc_values: Vec<LengthPercentage> = Vec::new();
    // The first header row group is laid out before the other rows and the first footer row
    // group after them. Any further ones are like other row groups
    let first_group = |inside: DisplayInside| {
        children.iter().copied().find(|child_id| {
            let styles = doc.nodes[*child_id].primary_styles();
            styles.is_some_and(|styles| styles.clone_display().inside() == inside)
        })
    };
    let header = first_group(DisplayInside::TableHeaderGroup);
    let footer = first_group(DisplayInside::TableFooterGroup);
    let row_group_order = |child_id: NodeId| match Some(child_id) {
        child if child == header => 0,
        child if child == footer => 2,
        _ => 1,
    };
    for order in 0..3 {
        for child_id in children.iter().copied() {
            if row_group_order(child_id) != order {
                continue;
            }
            collect_table_cells(
                doc,
                child_id,
                wm,
                is_fixed,
                border_collapse,
                &mut row,
                &mut cursor,
                &mut cells,
                &mut oof_children,
                &mut captions,
                &mut rows,
                &mut column_sizes,
                &mut percent_columns,
                &mut anonymous,
            );
        }
    }
    let remaining_column = if is_fixed {
        style_helpers::minmax(style_helpers::length(0.0), style_helpers::fr(1.0))
    } else {
        style_helpers::auto()
    };
    // Trailing `<col>` columns which contain no cells and have no definite width
    // (i.e. would be zero-width) are dropped, so they don't add border-spacing.
    while column_sizes.len() > cursor.num_columns as usize
        && column_sizes
            .last()
            .is_some_and(|c| c.min.into_raw().tag() == taffy::CompactLength::AUTO_TAG)
    {
        column_sizes.pop();
        columns.pop();
    }
    let num_columns = cursor.num_columns.max(column_sizes.len() as u16);
    column_sizes.resize(num_columns as usize, remaining_column);
    if is_fixed {
        // In the fixed table layout algorithm, percentage column widths resolve against
        // the table's content width minus the horizontal border-spacing between columns,
        // whereas Taffy resolves percentage tracks against the container's inner width
        // (from which only the outer border-spacing has been removed via padding). Fold
        // the inner border-spacing into the percentage using `calc(N% - N * spacing)`.
        let spacing_x = match border_collapse {
            BorderCollapse::Separate => border_spacing.width.px(),
            BorderCollapse::Collapse => 0.0,
        };
        let inner_spacing = spacing_x * num_columns.saturating_sub(1) as f32;
        let mut percent_track = |percent: f32, extra: f32| -> TrackSizingFunction {
            let extra = extra - percent * inner_spacing;
            if extra == 0.0 {
                style_helpers::percent(percent)
            } else {
                percent_plus_length(&mut calc_values, percent, extra)
            }
        };

        // Each column's percentage, with the padding and border to add to it
        // (percentage widths on cells apply to the cell's content box)
        let mut percent_of = vec![None; column_sizes.len()];
        for (i, column) in column_sizes.iter().enumerate() {
            if column.max.into_raw().tag() == taffy::CompactLength::PERCENT_TAG {
                percent_of[i] = Some((column.max.into_raw().value(), 0.0));
            }
        }
        for (col_idx, percent, extra) in percent_columns {
            if let Some(slot) = percent_of.get_mut(col_idx as usize) {
                *slot = Some((percent, extra));
            }
        }
        // Percentages adding up to more than 100% are scaled down to share the
        // table, as browsers do
        let total: f32 = percent_of.iter().flatten().map(|(p, _)| *p).sum();
        let overfull = total > 1.0;

        for (i, column) in column_sizes.iter_mut().enumerate() {
            if let Some((percent, extra)) = percent_of[i] {
                *column = if overfull {
                    percent_track(percent / total, 0.0)
                } else {
                    percent_track(percent, extra)
                };
            } else if column.max.is_auto() {
                *column = remaining_column;
            }
        }
    }

    style.grid_template_columns = column_sizes.into_iter().map(|dim| dim.into()).collect();
    // A row's `height` is a minimum: the row grows to fit the content of its cells.
    // Excess table height is distributed to unconstrained rows (via the stretching of
    // `auto` tracks) if there are any, and to all rows otherwise. So constrained rows
    // use a `max-content` (rather than `auto`) maximum when there are unconstrained rows.
    let has_unconstrained_rows = rows.iter().any(|row| !row.is_constrained);
    style.grid_template_rows = rows
        .iter()
        .map(|row| {
            let min = match row.height {
                Some(height) => style_helpers::length(height),
                None => style_helpers::auto(),
            };
            let max = if row.is_constrained && has_unconstrained_rows {
                style_helpers::max_content()
            } else {
                style_helpers::auto()
            };
            style_helpers::minmax(min, max)
        })
        .collect();

    let mut row_sides = 0.0f32;
    let gap: taffy::Size<taffy::LengthPercentage> = match border_collapse {
        BorderCollapse::Separate => {
            // In the separated borders model, `border-spacing` also applies between
            // the table border and the outermost cells, in addition to between cells.
            let spacing_x = border_spacing.width.px();
            let spacing_y = border_spacing.height.px();
            let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
            style.padding = taffy::Rect {
                left: style_helpers::length(padding.left + spacing_x),
                right: style_helpers::length(padding.right + spacing_x),
                top: style_helpers::length(padding.top + spacing_y),
                bottom: style_helpers::length(padding.bottom + spacing_y),
            };
            taffy::Size {
                width: style_helpers::length(spacing_x),
                height: style_helpers::length(spacing_y),
            }
        }
        // The grid has one gap per axis, so every collapsed border takes the widest cell
        // border (a border between two cells resolves to the wider one, so a cell
        // without borders next to cells with borders does not narrow the lines).
        BorderCollapse::Collapse => {
            let (mut x, mut y) = (0.0f32, 0.0f32);
            let mut last_group = None;
            for row in &rows {
                let group = row.group.filter(|_| row.group != last_group);
                last_group = row.group;
                for node_id in [Some(row.node_id), group].into_iter().flatten() {
                    let Some(styles) = doc.nodes[node_id].primary_styles() else {
                        continue;
                    };
                    let border = styles.get_border();
                    y = y
                        .max(side_width(
                            border.border_top_width.0,
                            border.border_top_style,
                        ))
                        .max(side_width(
                            border.border_bottom_width.0,
                            border.border_bottom_style,
                        ));
                    // Their other sides are only at the edges of the table
                    row_sides = row_sides
                        .max(side_width(
                            border.border_left_width.0,
                            border.border_left_style,
                        ))
                        .max(side_width(
                            border.border_right_width.0,
                            border.border_right_style,
                        ));
                }
            }
            for cell in &cells {
                let Some(styles) = doc.nodes[cell.node_id].primary_styles() else {
                    continue;
                };
                let border = styles.get_border();
                x = x
                    .max(side_width(
                        border.border_left_width.0,
                        border.border_left_style,
                    ))
                    .max(side_width(
                        border.border_right_width.0,
                        border.border_right_style,
                    ));
                y = y
                    .max(side_width(
                        border.border_top_width.0,
                        border.border_top_style,
                    ))
                    .max(side_width(
                        border.border_bottom_width.0,
                        border.border_bottom_style,
                    ));
            }
            taffy::Size {
                width: style_helpers::length(x),
                height: style_helpers::length(y),
            }
        }
    };

    if border_collapse == BorderCollapse::Collapse {
        // The table's edge takes the wider of its own border and the cells'
        // (as in Chromium, which resolves each outer border to the widest of
        // the table's and the adjoining cells' borders).
        let own = style.border.resolve_or_zero(None, resolve_calc_value);
        let gap: taffy::Size<f32> = taffy::Size {
            width: gap.width.resolve_or_zero(None, resolve_calc_value),
            height: gap.height.resolve_or_zero(None, resolve_calc_value),
        };
        style.border = taffy::Rect {
            left: style_helpers::length(own.left.max(gap.width).max(row_sides)),
            right: style_helpers::length(own.right.max(gap.width).max(row_sides)),
            top: style_helpers::length(own.top.max(gap.height)),
            bottom: style_helpers::length(own.bottom.max(gap.height)),
        };
    }
    style.gap = gap.map(Some);

    let layout_children = cells
        .iter()
        .map(|cell| cell.node_id)
        .chain(oof_children.iter().map(|(node_id, _)| *node_id))
        .chain(captions.iter().map(|(node_id, _)| *node_id))
        .collect();
    let root_node = &mut doc.nodes[table_root_node_id];
    root_node.children = children;

    (
        TableContext {
            style,
            cells,
            oof_children,
            captions,
            caption_space: AtomicRefCell::new((0.0, 0.0)),
            rows,
            columns,
            computed_grid_info: AtomicRefCell::new(None),
            border_collapse,
            is_fixed,
            calc_values,
        },
        layout_children,
        anonymous.boxes,
    )
}

/// Collect `<col>` elements (and `display: table-column` elements) along with their
/// widths, which take precedence over cell widths in the fixed table layout algorithm.
/// Columns without a specified width are recorded as `auto`.
fn collect_columns(
    doc: &mut BaseDocument,
    node_id: NodeId,
    wm: WritingMode,
    columns: &mut Vec<TableColumn>,
    column_sizes: &mut Vec<TrackSizingFunction>,
) {
    let node = &doc.nodes[node_id];
    if !node.is_element() {
        return;
    }
    let Some(display) = node.display_style() else {
        return;
    };

    match display.inside() {
        DisplayInside::TableColumnGroup => {
            let first_column = columns.len();
            let children = std::mem::take(&mut doc.nodes[node_id].children);
            for child_id in children.iter().copied() {
                collect_columns(doc, child_id, wm, columns, column_sizes);
            }
            doc.nodes[node_id].children = children;
            for column in &mut columns[first_column..] {
                column.group.get_or_insert(node_id);
            }
        }
        DisplayInside::TableColumn => {
            let style = table_taffy_style(&node.primary_styles().unwrap(), wm);
            let span: u16 = node
                .attr(local_name!("span"))
                .and_then(|val| val.parse::<u16>().ok())
                .map(|v| v.max(1))
                .unwrap_or(1);
            let column: TrackSizingFunction = match style.size.width.tag() {
                taffy::CompactLength::LENGTH_TAG => {
                    // A definite `max-width` clamps the column width; a zero width is treated as auto
                    let mut width = style.size.width.value();
                    if style.max_size.width.into_raw().tag() == taffy::CompactLength::LENGTH_TAG {
                        width = width.min(style.max_size.width.into_raw().value());
                    }
                    if width > 0.0 {
                        style_helpers::length(width)
                    } else {
                        style_helpers::auto()
                    }
                }
                taffy::CompactLength::PERCENT_TAG => {
                    style_helpers::percent(style.size.width.value())
                }
                // Browsers treat calc() widths on columns as auto
                _ => style_helpers::auto(),
            };
            // A definite `min-width` on a column acts as a floor on its width
            let column = match style.min_size.width.into_raw().tag() {
                taffy::CompactLength::LENGTH_TAG if column.max.is_auto() => style_helpers::minmax(
                    style_helpers::length(style.min_size.width.into_raw().value()),
                    style_helpers::auto(),
                ),
                _ => column,
            };
            for _ in 0..span {
                columns.push(TableColumn {
                    node_id,
                    group: None,
                });
                column_sizes.push(column);
            }
        }
        _ => {}
    }
}

/// The anonymous cells around the children of a table, a row group or a row which aren't table
/// parts, see <https://drafts.csswg.org/css-tables/#fixup>
struct AnonymousCells {
    table_id: NodeId,
    /// The cell that the next such child goes to
    open_cell: Option<NodeId>,
    is_in_row: bool,
    /// All boxes that were created. The table owns them.
    boxes: Vec<NodeId>,
}

impl AnonymousCells {
    #[allow(clippy::too_many_arguments)]
    fn wrap(
        &mut self,
        doc: &mut BaseDocument,
        child_id: NodeId,
        row: &mut u16,
        cursor: &mut ColumnCursor,
        cells: &mut Vec<TableCell>,
        rows: &mut Vec<TableRow>,
        columns: &mut Vec<TrackSizingFunction>,
    ) {
        if let Some(cell_id) = self.open_cell {
            doc.nodes[cell_id].children.push(child_id);
            return;
        }
        // TODO: inherit from the row and not from the table
        let cell_id = create_anonymous_box(doc, self.table_id);
        self.boxes.push(cell_id);
        self.open_cell = Some(cell_id);
        doc.nodes[cell_id].children.push(child_id);

        if !self.is_in_row {
            let row_id = create_anonymous_box(doc, self.table_id);
            self.boxes.push(row_id);
            *row += 1;
            cursor.start_row();
            rows.push(TableRow {
                node_id: row_id,
                group: None,
                height: None,
                is_constrained: false,
            });
        }

        let column = cursor.next_free();
        if *row == 1 && columns.len() <= column as usize {
            columns.resize(column as usize + 1, style_helpers::auto());
        }
        cells.push(TableCell {
            node_id: cell_id,
            row: row.saturating_sub(1),
            column,
            colspan: 1,
            rowspan: 1,
            width: ColumnWidth::Auto,
            style: taffy::Style {
                grid_column: taffy::Line {
                    start: style_helpers::auto(),
                    end: style_helpers::span(1),
                },
                grid_row: taffy::Line {
                    start: style_helpers::line(*row as i16),
                    end: style_helpers::span(1),
                },
                ..Default::default()
            },
        });
        cursor.place(1, 1);
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_table_cells(
    doc: &mut BaseDocument,
    node_id: NodeId,
    wm: WritingMode,
    is_fixed: bool,
    border_collapse: BorderCollapse,
    row: &mut u16,
    cursor: &mut ColumnCursor,
    cells: &mut Vec<TableCell>,
    oof_children: &mut Vec<(NodeId, taffy::Position)>,
    captions: &mut Vec<(NodeId, CaptionSide)>,
    rows: &mut Vec<TableRow>,
    columns: &mut Vec<TrackSizingFunction>,
    percent_columns: &mut Vec<(u16, f32, f32)>,
    anonymous: &mut AnonymousCells,
) {
    let node = &mut doc.nodes[node_id];

    if !node.is_element() {
        // White space between the parts of a table is dropped even if it is preserved elsewhere
        let is_text = node
            .text_data()
            .is_some_and(|text| !text.content.chars().all(|c| c.is_ascii_whitespace()));
        if is_text || (node.is_text_node() && anonymous.open_cell.is_some()) {
            anonymous.wrap(doc, node_id, row, cursor, cells, rows, columns);
        }
        return;
    }

    let Some(display) = node.display_style() else {
        #[cfg(feature = "tracing")]
        tracing::info!("Ignoring table descendent because it has no styles");
        return;
    };

    if display.outside() == DisplayOutside::None {
        node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
        return;
    }

    // Absolutely positioned boxes are out-of-flow: they are laid out by their containing
    // block rather than as part of the table grid.
    let position = node.primary_styles().unwrap().clone_position();
    if position.is_absolutely_positioned() {
        oof_children.push((node_id, stylo_taffy::convert::position(position)));
        return;
    }

    if display.outside() == DisplayOutside::TableCaption {
        let side = node
            .primary_styles()
            .unwrap()
            .get_inherited_table()
            .caption_side;
        captions.push((node_id, side));
        anonymous.open_cell = None;
        return;
    }

    match display.inside() {
        DisplayInside::TableRowGroup
        | DisplayInside::TableHeaderGroup
        | DisplayInside::TableFooterGroup
        | DisplayInside::Contents => {
            let is_group = display.inside() != DisplayInside::Contents;
            if is_group {
                anonymous.open_cell = None;
            }
            let first_row = rows.len();
            let children = std::mem::take(&mut doc.nodes[node_id].children);
            for child_id in children.iter().copied() {
                collect_table_cells(
                    doc,
                    child_id,
                    wm,
                    is_fixed,
                    border_collapse,
                    row,
                    cursor,
                    cells,
                    oof_children,
                    captions,
                    rows,
                    columns,
                    percent_columns,
                    anonymous,
                );
            }
            doc.nodes[node_id].children = children;
            if is_group {
                anonymous.open_cell = None;
                for row in &mut rows[first_row..] {
                    row.group.get_or_insert(node_id);
                }
            }
        }
        DisplayInside::TableRow => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            *row += 1;
            cursor.start_row();
            anonymous.open_cell = None;
            anonymous.is_in_row = true;

            let height = node.primary_styles().and_then(|style| {
                let height = stylo_taffy::convert::dimension(style.get_height());
                (height.tag() == taffy::CompactLength::LENGTH_TAG).then(|| height.value())
            });
            rows.push(TableRow {
                node_id,
                group: None,
                height,
                is_constrained: height.is_some(),
            });

            let children = std::mem::take(&mut doc.nodes[node_id].children);
            for child_id in children.iter().copied() {
                collect_table_cells(
                    doc,
                    child_id,
                    wm,
                    is_fixed,
                    border_collapse,
                    row,
                    cursor,
                    cells,
                    oof_children,
                    captions,
                    rows,
                    columns,
                    percent_columns,
                    anonymous,
                );
            }
            doc.nodes[node_id].children = children;
            anonymous.open_cell = None;
            anonymous.is_in_row = false;
        }
        DisplayInside::TableCell => {
            anonymous.open_cell = None;
            // node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            let stylo_style = &node.primary_styles().unwrap();
            let colspan: u16 = node
                .attr(local_name!("colspan"))
                .and_then(|val| val.parse().ok())
                .unwrap_or(1);
            let rowspan: u16 = node
                .attr(local_name!("rowspan"))
                .and_then(|val| val.parse::<u16>().ok())
                .map(|v| v.clamp(1, 65534))
                .unwrap_or(1);
            let mut style = table_taffy_style(stylo_style, wm);
            let col = cursor.next_free();

            // In the collapsed borders model the borders are laid out as gutters between
            // the cells (see the table's `gap`) rather than as part of the cells
            if border_collapse == BorderCollapse::Collapse {
                style.border = taffy::Rect::ZERO.map(style_helpers::length);
            }

            // In the fixed table layout algorithm the widths of columns are not
            // affected by cell contents, so cells must not impose a min-content
            // floor on their tracks.
            if is_fixed {
                style.min_size.width = style_helpers::length(0.0);
            }

            // Column widths from `<col>` elements take precedence over cell widths
            let col_needs_width =
                (col as usize) >= columns.len() || columns[col as usize].max.is_auto();
            if *row == 1 && col_needs_width {
                let column: TrackSizingFunction = match style.size.width.tag() {
                    taffy::CompactLength::LENGTH_TAG => {
                        let len = style.size.width.value();
                        let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
                        let border = style.border.resolve_or_zero(None, resolve_calc_value);
                        match style.box_sizing {
                            taffy::BoxSizing::ContentBox => style_helpers::length(
                                len + padding.left + padding.right + border.left + border.right,
                            ),
                            taffy::BoxSizing::BorderBox => style_helpers::length(len),
                        }
                    }
                    taffy::CompactLength::PERCENT_TAG => {
                        if is_fixed {
                            let extra = match style.box_sizing {
                                taffy::BoxSizing::ContentBox => {
                                    let padding =
                                        style.padding.resolve_or_zero(None, resolve_calc_value);
                                    let border =
                                        style.border.resolve_or_zero(None, resolve_calc_value);
                                    padding.left + padding.right + border.left + border.right
                                }
                                taffy::BoxSizing::BorderBox => 0.0,
                            };
                            // Resolved in `build_table_context` once the column count is known
                            percent_columns.push((col, style.size.width.value(), extra));
                            style_helpers::percent(style.size.width.value())
                        } else {
                            style_helpers::auto()
                        }
                    }
                    taffy::CompactLength::AUTO_TAG => style_helpers::auto(),
                    // Dimension values are always length, percentage, auto or calc(),
                    // so any other tag is a calc() value. Pass it through so that
                    // Taffy resolves it against the table's inner width.
                    _ => style.size.width.into(),
                };
                if (col as usize) < columns.len() {
                    if !column.max.is_auto() {
                        columns[col as usize] = column;
                    }
                } else {
                    columns.resize(col as usize, style_helpers::auto());
                    columns.push(column);
                }
            }

            // The margin properties do not apply to table-internal elements
            style.margin = taffy::Rect::ZERO.map(style_helpers::length);

            // Let Taffy auto-place the column. Combined with
            // `grid_auto_flow: RowDense` set on the table root, each cell
            // scans from the first track in its row for a free position,
            // which makes cells automatically skip columns occupied by
            // rowspan cells from earlier rows.
            style.grid_column = taffy::Line {
                start: style_helpers::auto(),
                end: style_helpers::span(colspan),
            };
            style.grid_row = taffy::Line {
                start: style_helpers::line(*row as i16),
                end: style_helpers::span(rowspan),
            };
            if rowspan == 1 && style.size.height.tag() == taffy::CompactLength::LENGTH_TAG {
                if let Some(row) = rows.last_mut() {
                    row.is_constrained = true;
                }
            }

            let width = match style.size.width.tag() {
                taffy::CompactLength::LENGTH_TAG => {
                    let len = style.size.width.value();
                    ColumnWidth::Fixed(match style.box_sizing {
                        taffy::BoxSizing::ContentBox => {
                            let padding = style.padding.resolve_or_zero(None, resolve_calc_value);
                            let border = style.border.resolve_or_zero(None, resolve_calc_value);
                            len + padding.left + padding.right + border.left + border.right
                        }
                        taffy::BoxSizing::BorderBox => len,
                    })
                }
                taffy::CompactLength::PERCENT_TAG if style.size.width.value() > 0.0 => {
                    ColumnWidth::Percent(style.size.width.value())
                }
                _ => ColumnWidth::Auto,
            };
            style.size.width = style_helpers::auto();
            cells.push(TableCell {
                node_id,
                row: row.saturating_sub(1),
                column: col,
                colspan: colspan.max(1),
                rowspan,
                width,
                style,
            });

            cursor.place(colspan, rowspan);
        }
        DisplayInside::Flow
        | DisplayInside::FlowRoot
        | DisplayInside::Flex
        | DisplayInside::Grid
        | DisplayInside::GridLanes
        | DisplayInside::Ruby
        | DisplayInside::RubyBase
        | DisplayInside::RubyBaseContainer
        | DisplayInside::RubyText
        | DisplayInside::RubyTextContainer
        | DisplayInside::Table
        | DisplayInside::WebkitBox => {
            anonymous.wrap(doc, node_id, row, cursor, cells, rows, columns);
        }
        DisplayInside::TableColumnGroup | DisplayInside::TableColumn => {
            anonymous.open_cell = None;
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            //Ignore
        }
        DisplayInside::Math => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Ignore unsupported MathML layout.
        }
        DisplayInside::None => {
            node.remove_damage(CONSTRUCT_DESCENDENT | CONSTRUCT_FC | CONSTRUCT_BOX);
            // Ignore
        }
    }
}

impl TableContext {
    /// How far the border box of a cell reaches outside of its grid area on each side. In the
    /// collapsed borders model, that is to the middle of the borders around it, which are laid
    /// out as gutters.
    pub(crate) fn cell_outset(&self) -> taffy::Size<f32> {
        match self.border_collapse {
            BorderCollapse::Separate => taffy::Size::ZERO,
            BorderCollapse::Collapse => self.style.gap.map(|gap| {
                gap.map_or(0.0, |gap| {
                    gap.resolve_or_zero(None, resolve_calc_value) / 2.0
                })
            }),
        }
    }
}

impl BaseDocument {
    /// Give the rows and row groups of a table, which take no part in its layout, the size and
    /// position that scripts expect to find.
    pub(crate) fn set_table_row_layouts(&mut self, table_id: NodeId, table: &TableContext) {
        let grid_info = table.computed_grid_info.borrow();
        let Some(grid_info) = &*grid_info else {
            return;
        };
        let outset = table.cell_outset();
        let columns = &grid_info.columns.positions;
        let (Some(first), Some(last)) = (columns.first(), columns.last()) else {
            return;
        };
        let (left, right) = (
            first.start.min(last.start) - outset.width,
            first.end.max(last.end) + outset.width,
        );
        let row_tracks = grid_info
            .rows
            .positions
            .iter()
            .skip(grid_info.rows.negative_implicit_tracks as usize);

        let mut set_layout = |node_id: NodeId, top: f32, bottom: f32| {
            let Some(node) = self.nodes.get_mut(node_id) else {
                return;
            };
            node.layout_parent.set(Some(table_id));
            let layout = node.unrounded_layout_mut();
            layout.location = taffy::Point { x: left, y: top };
            layout.size = taffy::Size {
                width: right - left,
                height: bottom - top,
            };
        };
        let mut group: Option<(NodeId, f32, f32)> = None;
        for (row, track) in table.rows.iter().zip(row_tracks) {
            let (top, bottom) = (track.start - outset.height, track.end + outset.height);
            set_layout(row.node_id, top, bottom);
            match (&mut group, row.group) {
                (Some((id, _, end)), Some(row_group)) if *id == row_group => *end = bottom,
                (_, row_group) => {
                    if let Some((id, start, end)) = group.take() {
                        set_layout(id, start, end);
                    }
                    group = row_group.map(|id| (id, top, bottom));
                }
            }
        }
        if let Some((id, start, end)) = group {
            set_layout(id, start, end);
        }

        let mut last_group = None;
        for row in &table.rows {
            self.track_sticky_box(row.node_id);
            if let Some(group) = row.group.filter(|_| row.group != last_group) {
                self.track_sticky_box(group);
            }
            last_group = row.group;
        }
    }

    /// See [`TableContext::cell_outset`]. Zero for everything but table cells.
    pub(crate) fn table_cell_outset(&self, node_id: NodeId) -> taffy::Size<f32> {
        let node = &self.nodes[node_id];
        let is_cell = node
            .display_style()
            .is_some_and(|display| display.inside() == DisplayInside::TableCell);
        let table = node
            .layout_parent
            .get()
            .filter(|_| is_cell)
            .and_then(|id| self.nodes.get(id)?.element_data());
        match table.map(|table| &table.special_data) {
            Some(SpecialElementData::TableRoot(table)) => table.cell_outset(),
            _ => taffy::Size::ZERO,
        }
    }
}

impl LayoutPassState<'_> {
    /// Lay out the grid of a table and its captions, which are above and below it. Unlike in the
    /// box model of CSS, the box of the table includes its captions, as `getBoundingClientRect`
    /// reports it. The border and the background are only around the grid.
    pub(crate) fn compute_table_with_captions(
        &mut self,
        table: &Arc<TableContext>,
        node_id: taffy::NodeId,
        inputs: taffy::LayoutInput,
    ) -> taffy::LayoutOutput {
        let compute_grid = |doc: &mut Self, inputs: taffy::LayoutInput| {
            let mut wrapper = TableTreeWrapper {
                doc,
                ctx: Arc::clone(table),
                style_override: None,
            };
            wrapper.style_override = wrapper.auto_layout_style(inputs);
            taffy::compute_grid_layout(&mut wrapper, node_id, inputs)
        };
        if table.captions.is_empty() {
            return compute_grid(self, inputs);
        }

        let margin_of = |doc: &Self, id: NodeId| {
            let style = doc.nodes[id].layout_style();
            taffy::CoreStyle::margin(&style)
                .resolve_or_zero(inputs.parent_size.width, resolve_calc_value)
        };
        let caption_inputs = |width: Option<f32>, available_width, run_mode| taffy::LayoutInput {
            run_mode,
            axis: taffy::RequestedAxis::Both,
            known_dimensions: taffy::Size {
                width,
                height: None,
            },
            available_space: taffy::Size {
                width: available_width,
                height: taffy::AvailableSpace::MaxContent,
            },
            ..inputs
        };

        // The table is at least as wide as the longest word of its captions
        let mut min_width = 0.0f32;
        for (id, _) in &table.captions {
            let margin = margin_of(self, *id);
            let input = caption_inputs(
                None,
                taffy::AvailableSpace::MinContent,
                RunMode::ComputeSize,
            );
            let size = self.compute_child_layout(taffy_node_id(*id), input).size;
            min_width = min_width.max(size.width + margin.left + margin.right);
        }
        let mut grid_inputs = taffy::LayoutInput {
            run_mode: RunMode::ComputeSize,
            axis: taffy::RequestedAxis::Both,
            ..inputs
        };
        let mut width = compute_grid(self, grid_inputs).size.width;
        if width < min_width {
            width = min_width;
            grid_inputs.known_dimensions.width = Some(width);
        }

        let mut space = (0.0, 0.0);
        let mut layouts = Vec::with_capacity(table.captions.len());
        for (index, (id, side)) in table.captions.iter().enumerate() {
            let margin = margin_of(self, *id);
            let caption_width = (width - margin.left - margin.right).max(0.0);
            let input = caption_inputs(
                Some(caption_width),
                taffy::AvailableSpace::Definite(caption_width),
                inputs.run_mode,
            );
            let mut output = self.compute_child_layout(taffy_node_id(*id), input);
            let space = match side {
                CaptionSide::Top => &mut space.0,
                CaptionSide::Bottom => &mut space.1,
            };
            let candidates = output.oof_candidates.take();
            let position = (*space + margin.top, output.size);
            layouts.push((*id, *side, index, margin, position, candidates));
            *space += margin.top + output.size.height + margin.bottom;
        }

        grid_inputs.run_mode = inputs.run_mode;
        grid_inputs.axis = inputs.axis;
        if let Some(height) = &mut grid_inputs.known_dimensions.height {
            *height = (*height - space.0 - space.1).max(0.0);
        }
        let mut output = compute_grid(self, grid_inputs);
        let grid_height = output.size.height;
        output.size.height += space.0 + space.1;
        for baseline in [&mut output.baselines.first, &mut output.baselines.last] {
            *baseline = baseline.map(|baseline| baseline + space.0);
        }
        if inputs.run_mode != RunMode::PerformLayout {
            return output;
        }

        *table.caption_space.borrow_mut() = space;
        if let Some(grid) = &mut *table.computed_grid_info.borrow_mut() {
            for track in &mut grid.rows.positions {
                track.start += space.0;
                track.end += space.0;
            }
        }
        for cell in &table.cells {
            let layout = self.nodes[cell.node_id].unrounded_layout_mut();
            layout.location.y += space.0;
        }
        output
            .oof_candidates
            .translate(taffy::Point { x: 0.0, y: space.0 });
        for (id, side, index, margin, (y, size), mut candidates) in layouts {
            let node = &self.nodes[id];
            let style = node.layout_style();
            let basis = Some(width);
            let border =
                taffy::CoreStyle::border(&style).resolve_or_zero(basis, resolve_calc_value);
            let padding =
                taffy::CoreStyle::padding(&style).resolve_or_zero(basis, resolve_calc_value);
            let start = match side {
                CaptionSide::Top => 0.0,
                CaptionSide::Bottom => space.0 + grid_height,
            };
            drop(style);
            let layout = self.nodes[id].unrounded_layout_mut();
            layout.order = (table.cells.len() + index) as u32;
            layout.location = taffy::Point {
                x: margin.left,
                y: start + y,
            };
            layout.size = size;
            layout.border = border;
            layout.padding = padding;
            layout.margin = margin;
            candidates.translate(layout.location);
            output.oof_candidates.append(&mut candidates);
        }
        output
    }
}

pub struct RangeIter(range::RangeIter<usize>);

impl Iterator for RangeIter {
    type Item = taffy::NodeId;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(taffy::NodeId::from)
    }
}

impl taffy::TraversePartialTree for TableTreeWrapper<'_, '_> {
    type ChildIter<'a>
        = RangeIter
    where
        Self: 'a;

    #[inline(always)]
    fn child_ids(&self, _node_id: taffy::NodeId) -> Self::ChildIter<'_> {
        RangeIter(range::Range::from(0..self.ctx.cells.len()).into_iter())
    }

    #[inline(always)]
    fn child_count(&self, _node_id: taffy::NodeId) -> usize {
        self.ctx.cells.len()
    }

    #[inline(always)]
    fn get_child_id(&self, _node_id: taffy::NodeId, index: usize) -> taffy::NodeId {
        index.into()
    }
}
impl taffy::TraverseTree for TableTreeWrapper<'_, '_> {}

impl taffy::LayoutPartialTree for TableTreeWrapper<'_, '_> {
    type CoreContainerStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    type CustomIdent = Atom;

    fn get_core_container_style(&self, _node_id: taffy::NodeId) -> &taffy::Style<Atom> {
        self.style_override.as_ref().unwrap_or(&self.ctx.style)
    }

    fn resolve_calc_value(&self, calc: CalcHandle, parent_size: f32) -> f32 {
        resolve_calc_value(calc, parent_size)
    }

    fn set_unrounded_layout(&mut self, node_id: taffy::NodeId, layout: &taffy::Layout) {
        let node_id = crate::taffy_node_id(self.ctx.cells[usize::from(node_id)].node_id);
        self.doc.set_unrounded_layout(node_id, layout)
    }

    fn compute_child_layout(
        &mut self,
        node_id: taffy::NodeId,
        mut inputs: taffy::tree::LayoutInput,
    ) -> taffy::LayoutOutput {
        // The min-content height of a cell is its max-content height: measure it once
        if inputs.available_space.height == taffy::AvailableSpace::MinContent {
            inputs.available_space.height = taffy::AvailableSpace::MaxContent;
        }
        let cell = &self.ctx.cells[usize::from(node_id)];
        let node_id = crate::taffy_node_id(cell.node_id);
        self.doc.compute_child_layout(node_id, inputs)
    }
}

impl taffy::LayoutGridContainer for TableTreeWrapper<'_, '_> {
    type GridContainerStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    type GridItemStyle<'a>
        = &'a taffy::Style<Atom>
    where
        Self: 'a;

    fn get_grid_container_style(&self, node_id: taffy::NodeId) -> Self::GridContainerStyle<'_> {
        self.get_core_container_style(node_id)
    }

    fn get_grid_child_style(&self, child_node_id: taffy::NodeId) -> Self::GridItemStyle<'_> {
        &self.ctx.cells[usize::from(child_node_id)].style
    }

    fn set_detailed_grid_info(
        &mut self,
        _node_id: taffy::NodeId,
        detailed_grid_info: DetailedGridInfo<Atom>,
    ) {
        *self.ctx.computed_grid_info.borrow_mut() = Some(detailed_grid_info);
    }
}

#[cfg(test)]
mod tests {
    use super::{ColumnWidth, distribute_auto_table_width};
    use ColumnWidth::*;

    #[test]
    fn percentage_columns_widen_an_auto_table() {
        use super::percent_max_width;
        let w = |max: &[f32], columns: &[ColumnWidth]| {
            (percent_max_width(max, columns) * 100.0).round() / 100.0
        };
        // Each percentage column holds its max-content width at its share.
        assert_eq!(w(&[57.0, 56.0], &[Percent(0.3), Percent(0.3)]), 190.0);
        // Past 100%, the last percentages are cut: 56 / 0.4.
        assert_eq!(w(&[51.0, 56.0], &[Percent(0.6), Percent(0.6)]), 140.0);
        // The other columns share what the percentages leave: 56 / 0.5.
        assert_eq!(w(&[28.0, 56.0], &[Percent(0.5), Auto]), 112.0);
        // Without percentages the columns' max-content widths.
        assert_eq!(w(&[28.0, 56.0], &[Auto, Fixed(56.0)]), 84.0);
        // No percentage left for a column with content.
        assert!(percent_max_width(&[28.0, 56.0], &[Percent(1.0), Auto]).is_infinite());
    }

    fn round(widths: Vec<f32>) -> Vec<f32> {
        widths
            .into_iter()
            .map(|w| (w * 10.0).round() / 10.0)
            .collect()
    }

    #[test]
    fn auto_columns_grow_from_min_to_max_content_by_the_same_fraction() {
        // A quantity column (min 20, max 40) next to a description (min 60,
        // max 400) in 300px: the 220px above the min-content widths go in
        // proportion to how much each column can grow (20 : 340), as in
        // Chromium. WebKit gave shares of the max-content widths (27.3, 272.7).
        let widths =
            distribute_auto_table_width(300.0, &[20.0, 60.0], &[40.0, 400.0], &[Auto; 2], true);
        assert_eq!(round(widths), vec![32.2, 267.8]);
    }

    #[test]
    fn narrow_columns_keep_their_min_content_width() {
        // Proportional shares below a column's min-content width are raised to
        // it, and the columns after it give the difference back.
        let widths = distribute_auto_table_width(
            200.0,
            &[30.0, 30.0, 50.0],
            &[30.0, 30.0, 500.0],
            &[Auto; 3],
            true,
        );
        assert_eq!(round(widths), vec![30.0, 30.0, 140.0]);
    }

    #[test]
    fn wide_tables_grow_auto_columns_in_proportion() {
        let widths =
            distribute_auto_table_width(400.0, &[10.0, 10.0], &[50.0, 150.0], &[Auto; 2], true);
        assert_eq!(round(widths), vec![100.0, 300.0]);
    }

    #[test]
    fn percentage_and_fixed_columns_come_first() {
        // 50% of 400 and a 100px column; the auto column gets the rest even
        // though its max-content width is larger.
        let widths = distribute_auto_table_width(
            400.0,
            &[10.0, 10.0, 10.0],
            &[20.0, 20.0, 900.0],
            &[Percent(0.5), Fixed(100.0), Auto],
            true,
        );
        assert_eq!(round(widths), vec![200.0, 100.0, 100.0]);
    }

    #[test]
    fn overallocated_percentages_are_cut_from_the_last_columns() {
        let widths = distribute_auto_table_width(
            100.0,
            &[0.0, 0.0],
            &[10.0, 10.0],
            &[Percent(0.8), Percent(0.6)],
            true,
        );
        assert_eq!(round(widths), vec![80.0, 20.0]);
    }

    #[test]
    fn min_content_widths_are_kept_when_space_runs_out() {
        // Fixed widths that do not fit shrink towards their min-content width.
        let widths = distribute_auto_table_width(
            100.0,
            &[20.0, 20.0],
            &[80.0, 80.0],
            &[Fixed(80.0), Fixed(80.0)],
            true,
        );
        assert_eq!(round(widths), vec![50.0, 50.0]);
    }
}
