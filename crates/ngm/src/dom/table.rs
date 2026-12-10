//! Tables: `<table>`, and `display: table` with its parts, laid out as
//! Chromium's LayoutNG lays them out (read from its source,
//! `third_party/blink/renderer/core/layout/table/`). The table is a grid
//! (Taffy's): each cell placed in its rows and columns, each row and row
//! group a box across its rows, painted under the cells. The columns are
//! sized as a table's from what the cells hold, measured before the page
//! is laid out (`Builder::size_table`; Taffy's `TableColumns` shares the
//! width out when the table's is known), the rows are as tall as their
//! cells, and each cell's content is moved down in it by its
//! `vertical-align` afterwards (`aligned`).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use taffy::prelude::*;
use taffy::{GridPlacement, Line, TableColumns};

use super::style::Computed;
use super::{Builder, Child, Element, Item, Kind, Show, describe};
use crate::text::Text;

/// What part of a table a box is (its `display`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    None,
    Table,
    Caption,
    Group(Section),
    Row,
    Cell,
    Column,
    ColumnGroup,
}

/// Which rows a row group holds: the header's go first, the footer's last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Head,
    Body,
    Foot,
}

impl Part {
    pub fn of(display: Option<&str>) -> Part {
        match display.map(str::trim) {
            Some("table" | "inline-table") => Part::Table,
            Some("table-caption") => Part::Caption,
            Some("table-header-group") => Part::Group(Section::Head),
            Some("table-row-group") => Part::Group(Section::Body),
            Some("table-footer-group") => Part::Group(Section::Foot),
            Some("table-row") => Part::Row,
            Some("table-cell") => Part::Cell,
            Some("table-column") => Part::Column,
            Some("table-column-group") => Part::ColumnGroup,
            _ => Part::None,
        }
    }
}

/// Where a cell's content goes in it (Chromium's
/// `ComputeContentAlignmentForTableCell`): `sub`, `super`, `text-top`,
/// `text-bottom` and lengths are `baseline` there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Top,
    Middle,
    Bottom,
    Baseline,
}

impl Align {
    fn of(v: Option<&str>) -> Option<Align> {
        match v.map(str::trim) {
            Some("inherit") => None,
            Some("top") => Some(Align::Top),
            Some("middle") => Some(Align::Middle),
            Some("bottom") => Some(Align::Bottom),
            _ => Some(Align::Baseline),
        }
    }
}

/// A table as laid out: where its cells are and what sizes its columns.
pub(super) struct Table {
    pub item: usize,
    pub columns: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    /// Each row's box (None: cells straight in a group or the table).
    pub row_boxes: Vec<Option<usize>>,
    /// border-spacing, across and down; nothing with collapsed borders.
    pub spacing: (f32, f32),
    /// `table-layout: fixed` with a width given.
    pub fixed: bool,
    /// The widths `<col>` and `<colgroup>` give, by column.
    pub given: Vec<Option<Measures>>,
    /// Collapsed borders, each edge's.
    pub edges: Option<Edges>,
}

pub(super) struct Cell {
    pub item: usize,
    pub row: usize,
    pub col: usize,
    pub rowspan: usize,
    pub colspan: usize,
    pub align: Align,
}

/// A cell's or a column's measures (Chromium's `CellInlineConstraint`):
/// its outer min-content and max-content widths, its percentage, and
/// whether a width is given.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measures {
    pub min: f32,
    pub max: f32,
    pub percent: Option<f32>,
    pub constrained: bool,
}

impl Measures {
    /// Two cells of one column (`CellInlineConstraint::Encompass`).
    fn encompass(&mut self, o: &Measures) {
        self.min = self.min.max(o.min);
        self.max = match (self.constrained, o.constrained) {
            (a, b) if a == b => self.max.max(o.max),
            (true, false) => self.max.max(o.min),
            _ => self.min.max(o.max),
        };
        self.constrained |= o.constrained;
        if o.percent.unwrap_or(0.0) > self.percent.unwrap_or(0.0) {
            self.percent = o.percent;
        }
    }
}

/// A column's constraints (`TableTypes::Column`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Column {
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub percent: Option<f32>,
    pub constrained: bool,
}

impl Column {
    /// A column given by `<col>` (`CreateColumn`).
    fn given(m: &Measures) -> Column {
        Column { min: Some(m.min), max: m.constrained.then_some(m.max), percent: m.percent.filter(|p| *p != 0.0), constrained: m.constrained }
    }

    /// Its cells' measures added (`Column::Encompass`, in an auto table).
    fn encompass(&mut self, cell: &Measures) {
        match self.min {
            Some(min) => {
                self.min = Some(min.max(cell.min));
                self.max = Some(if self.constrained {
                    let max = self.max.unwrap_or(0.0);
                    if cell.constrained { max.max(cell.max) } else { max.max(cell.min) }
                } else {
                    self.max.unwrap_or(0.0).max(cell.max)
                });
            }
            None => {
                self.min = Some(cell.min);
                self.max = Some(cell.max);
            }
        }
        if let (Some(min), Some(max)) = (self.min, self.max) {
            self.max = Some(max.max(min));
        }
        if cell.percent.unwrap_or(0.0) > self.percent.unwrap_or(0.0) {
            self.percent = cell.percent;
        }
        self.constrained |= cell.constrained;
    }

    fn min(&self) -> f32 {
        self.min.unwrap_or(0.0)
    }

    fn max(&self) -> f32 {
        self.max.unwrap_or(0.0)
    }

    fn percent_of(&self, target: f32) -> f32 {
        self.min().max(self.percent.unwrap_or(0.0) * target / 100.0)
    }

    fn is_fixed(&self) -> bool {
        self.constrained && self.percent.is_none() && self.max.is_some()
    }
}

/// Shares `target` out among auto columns as Chromium does
/// (`DistributeInlineSizeToComputedInlineSizeAuto`): from each at its
/// least, percentage columns grow first, then fixed ones, then auto ones,
/// each in proportion to what it would gain; past every column's most,
/// auto columns (else fixed, else percentage ones) take the rest in
/// proportion to their most.
pub fn distribute_auto(target: f32, columns: &[Column], constrained_target: bool) -> Vec<f32> {
    let mut sizes = vec![0.0; columns.len()];
    if columns.is_empty() {
        return sizes;
    }
    let (mut percent_n, mut fixed_n, mut auto_n) = (0usize, 0usize, 0usize);
    let mut guess = [0.0f32; 4];
    let mut increase = [0.0f32; 4];
    let (mut total_percent, mut auto_max, mut fixed_max) = (0.0f32, 0.0f32, 0.0f32);
    for c in columns {
        if let Some(p) = c.percent {
            percent_n += 1;
            total_percent += p;
            let size = c.percent_of(target);
            guess[0] += c.min();
            guess[1] += size;
            guess[2] += size;
            guess[3] += size;
            increase[1] += size - c.min();
        } else if c.constrained {
            fixed_n += 1;
            fixed_max += c.max();
            guess[0] += c.min();
            guess[1] += c.min();
            guess[2] += c.max();
            guess[3] += c.max();
            increase[2] += c.max() - c.min();
        } else {
            auto_n += 1;
            auto_max += c.max();
            guess[0] += c.min();
            guess[1] += c.min();
            guess[2] += c.min();
            guess[3] += c.max();
            increase[3] += c.max() - c.min();
        }
    }
    let target = target.max(guess[0]);
    let start = (0..4).find(|&g| guess[g] >= target).unwrap_or(4);
    // What is left over after rounding goes to the last column grown.
    let mut last = None;
    let mut handed = 0.0;
    match start {
        0 => {
            for (s, c) in sizes.iter_mut().zip(columns) {
                *s = c.min();
            }
            return sizes;
        }
        1 => {
            let room = target - guess[0];
            for (k, c) in columns.iter().enumerate() {
                sizes[k] = c.min();
                if c.percent.is_some() {
                    let delta = if increase[1] > 0.0 { room * (c.percent_of(target) - c.min()) / increase[1] } else { room / percent_n as f32 };
                    sizes[k] += delta;
                    handed += delta;
                    last = Some(k);
                }
            }
            if let Some(k) = last {
                sizes[k] += room - handed;
            }
        }
        2 => {
            let room = target - guess[1];
            for (k, c) in columns.iter().enumerate() {
                if c.percent.is_some() {
                    sizes[k] = c.percent_of(target);
                } else if c.constrained {
                    let delta = if increase[2] > 0.0 { room * (c.max() - c.min()) / increase[2] } else { room / fixed_n as f32 };
                    sizes[k] = c.min() + delta;
                    handed += delta;
                    last = Some(k);
                } else {
                    sizes[k] = c.min();
                }
            }
            if let Some(k) = last {
                sizes[k] += room - handed;
            }
        }
        3 => {
            let room = target - guess[2];
            // Exactly the most: no wrapping from rounding.
            let exact = target == guess[3];
            for (k, c) in columns.iter().enumerate() {
                if c.percent.is_some() {
                    sizes[k] = c.percent_of(target);
                } else if c.constrained || exact {
                    sizes[k] = c.max();
                } else {
                    let delta = if increase[3] > 0.0 { room * (c.max() - c.min()) / increase[3] } else { room / auto_n as f32 };
                    sizes[k] = c.min() + delta;
                    handed += delta;
                    last = Some(k);
                }
            }
            if let Some(k) = last.filter(|_| !exact) {
                sizes[k] += room - handed;
            }
        }
        _ => {
            let room = target - guess[3];
            if auto_n > 0 {
                for (k, c) in columns.iter().enumerate() {
                    if c.percent.is_some() {
                        sizes[k] = c.percent_of(target);
                    } else if c.constrained {
                        sizes[k] = c.max();
                    } else {
                        let delta = if auto_max > 0.0 { room * c.max() / auto_max } else { room / auto_n as f32 };
                        sizes[k] = c.max() + delta;
                        handed += delta;
                        last = Some(k);
                    }
                }
            } else if fixed_n > 0 && constrained_target {
                for (k, c) in columns.iter().enumerate() {
                    if c.percent.is_some() {
                        sizes[k] = c.percent_of(target);
                    } else {
                        let delta = if fixed_max > 0.0 { room * c.max() / fixed_max } else { room / fixed_n as f32 };
                        sizes[k] = c.max() + delta;
                        handed += delta;
                        last = Some(k);
                    }
                }
            } else if percent_n > 0 {
                for (k, c) in columns.iter().enumerate() {
                    let Some(p) = c.percent else { continue };
                    let delta = if total_percent != 0.0 { room * p / total_percent } else { room / percent_n as f32 };
                    sizes[k] = c.percent_of(target) + delta;
                    handed += delta;
                    last = Some(k);
                }
            } else {
                for (s, c) in sizes.iter_mut().zip(columns) {
                    *s = c.max();
                }
            }
            if let Some(k) = last {
                sizes[k] += room - handed;
            }
        }
    }
    sizes
}

/// Shares `target` out among a fixed table's columns
/// (`SynchronizeAssignableTableInlineSizeAndColumnsFixed`): those with a
/// width keep it (scaled down if they don't fit, up if nothing else is
/// there to grow), percentages are of the target, and the rest is shared
/// equally among the others.
pub fn distribute_fixed(target: f32, columns: &[Column]) -> Vec<f32> {
    let n = columns.len();
    let mut sizes = vec![0.0; n];
    if n == 0 {
        return sizes;
    }
    let fixed = |c: &Column| c.is_fixed() && c.max() != 0.0;
    let zero = |c: &Column| c.constrained && c.max() == 0.0;
    let (mut percent_n, mut auto_n, mut fixed_n, mut zero_n) = (0, 0, 0, 0);
    let (mut total_percent, mut total_fixed) = (0.0f32, 0.0f32);
    for c in columns {
        if c.percent.is_some() {
            percent_n += 1;
            total_percent += c.percent_of(target);
        } else if fixed(c) {
            fixed_n += 1;
            total_fixed += c.max();
        } else if zero(c) {
            zero_n += 1;
        } else {
            auto_n += 1;
        }
    }
    let mut last = None;
    let mut assigned = 0.0;
    if fixed_n > 0 {
        let room = (target - total_percent).max(0.0);
        let scale = if (total_fixed < room && auto_n == 0) || total_fixed > target { if total_fixed != 0.0 { Some(room / total_fixed) } else { None } } else { Some(1.0) };
        for (k, c) in columns.iter().enumerate().filter(|(_, c)| fixed(c)) {
            sizes[k] = scale.map_or(target / fixed_n as f32, |s| s * c.max());
            assigned += sizes[k];
            last = Some(k);
        }
    }
    if assigned >= target {
        return sizes;
    }
    if percent_n > 0 {
        let room = target - assigned;
        let scale = if (total_percent < room && auto_n == 0) || total_percent > room { if total_percent != 0.0 { Some(room / total_percent) } else { None } } else { Some(1.0) };
        for (k, c) in columns.iter().enumerate().filter(|(_, c)| c.percent.is_some()) {
            sizes[k] = scale.map_or(room / percent_n as f32, |s| s * c.percent_of(target));
            assigned += sizes[k];
            last = Some(k);
        }
    }
    let room = target - assigned;
    let all_zero = zero_n == n;
    for (k, c) in columns.iter().enumerate() {
        if c.percent.is_some() || fixed(c) || (zero(c) && !all_zero) {
            continue;
        }
        sizes[k] = room / if all_zero { zero_n } else { auto_n } as f32;
        assigned += sizes[k];
        last = Some(k);
    }
    if let Some(k) = last {
        sizes[k] += target - assigned;
    }
    sizes
}

/// A cell spanning columns, its measures shared among them
/// (`DistributeColspanCellToColumnsAuto`).
fn spread(cell: &Measures, columns: &mut [Column], spacing: f32) {
    if columns.is_empty() {
        return;
    }
    let inner = spacing * (columns.len() - 1) as f32;
    let min = (cell.min - inner).max(0.0);
    let max = (cell.max - inner).max(0.0);
    if let Some(p) = cell.percent {
        let given: f32 = columns.iter().filter_map(|c| c.percent).sum();
        let others: Vec<usize> = (0..columns.len()).filter(|&k| columns[k].percent.is_none()).collect();
        let others_max: f32 = others.iter().map(|&k| columns[k].max()).sum();
        let surplus = p - given;
        if surplus > 0.0 && !others.is_empty() {
            for &k in &others {
                columns[k].percent = Some(if others_max != 0.0 { surplus * columns[k].max() / others_max } else { surplus / others.len() as f32 });
            }
        }
    }
    for c in columns.iter_mut() {
        c.min.get_or_insert(0.0);
        c.max.get_or_insert(0.0);
    }
    let sizes = distribute_auto(min, columns, true);
    for (c, s) in columns.iter_mut().zip(&sizes) {
        c.min = Some(c.min().max(*s));
    }
    let sizes = distribute_auto(max, columns, cell.constrained);
    for (c, s) in columns.iter_mut().zip(&sizes) {
        c.max = Some(c.min().max(c.max()).max(*s));
    }
}

/// The table's narrowest and widest its columns can be, without what
/// isn't shared out (`ComputeGridInlineMinMax`).
pub fn grid_min_max(columns: &[Column], fixed: bool) -> (f32, f32) {
    let (mut min, mut max) = (0.0f32, 0.0f32);
    let (mut from_percent, mut others_max, mut percent_sum) = (0.0f32, 0.0f32, 0.0f32);
    for c in columns {
        min += if fixed && c.is_fixed() { c.max() } else { c.min() };
        match c.percent.filter(|p| *p > 0.0) {
            Some(p) => {
                if c.max() > 0.0 {
                    from_percent = from_percent.max(100.0 / p * c.max());
                }
            }
            None => others_max += c.max(),
        }
        max += c.max();
        percent_sum += c.percent.unwrap_or(0.0);
    }
    let percent_sum = percent_sum.min(100.0);
    if percent_sum > 0.0 {
        if others_max != 0.0 {
            max = max.max(if percent_sum == 100.0 { f32::MAX / 4.0 } else { 100.0 / (100.0 - percent_sum) * others_max });
        }
        max = max.max(from_percent);
    }
    (min, max.max(min))
}

/// A border on an edge between cells, as collapsed borders merge them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Edge {
    pub width: f32,
    pub style: Rc<str>,
    pub color: super::css::Rgba,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Slot {
    Empty,
    /// Inside a cell that spans it.
    Inside,
    Border(Edge),
}

/// Collapsed borders (`TableBorders`): the edges across, a line for each
/// row and one more, and down, a line for each column and one more.
pub(super) struct Edges {
    pub across: Vec<Vec<Slot>>,
    pub down: Vec<Vec<Slot>>,
}

/// Chromium's order of border styles, for which wins between equals.
fn rank(style: &str) -> u8 {
    match style {
        "hidden" => 1,
        "inset" => 2,
        "groove" => 3,
        "outset" => 4,
        "ridge" => 5,
        "dotted" => 6,
        "dashed" => 7,
        "solid" => 8,
        "double" => 9,
        _ => 0,
    }
}

impl Edges {
    fn new(rows: usize, columns: usize) -> Edges {
        Edges { across: vec![vec![Slot::Empty; columns]; rows + 1], down: vec![vec![Slot::Empty; columns + 1]; rows] }
    }

    /// One box's borders merged into the edges round the cells it covers
    /// (`MergeBorders`): a border goes on an edge if it is hidden, wider,
    /// or as wide and of a style that ranks higher; what was there first
    /// wins a tie (cells, then rows, then groups, then the table).
    fn merge(&mut self, s: &Computed, viewport: (f32, f32), row: usize, col: usize, rows: usize, cols: usize) {
        let u = s.units(viewport);
        let side = |name: &str| -> Option<Edge> {
            let style = s.get(&format!("border{name}Style")).unwrap_or("none");
            if style == "none" {
                return None;
            }
            let width = if style == "hidden" { 0.0 } else { super::paint::border_width(s, name, &u) };
            Some(Edge { width, style: style.into(), color: s.color_of(&format!("border{name}Color")).unwrap_or(s.color) })
        };
        let put = |slot: &mut Slot, e: &Edge| {
            let wins = match slot {
                Slot::Inside => false,
                Slot::Empty => true,
                Slot::Border(old) => {
                    if &*e.style == "hidden" {
                        true
                    } else if &*old.style == "hidden" {
                        false
                    } else {
                        e.width > old.width || (e.width == old.width && rank(&e.style) > rank(&old.style))
                    }
                }
            };
            if wins {
                *slot = Slot::Border(e.clone());
            }
        };
        if let Some(e) = side("Top") {
            for c in col..col + cols {
                put(&mut self.across[row][c], &e);
            }
        }
        if let Some(e) = side("Bottom") {
            for c in col..col + cols {
                put(&mut self.across[row + rows][c], &e);
            }
        }
        if let Some(e) = side("Left") {
            for r in row..row + rows {
                put(&mut self.down[r][col], &e);
            }
        }
        if let Some(e) = side("Right") {
            for r in row..row + rows {
                put(&mut self.down[r][col + cols], &e);
            }
        }
    }

    /// The edges a cell spanning rows or columns covers aren't drawn.
    fn inside(&mut self, row: usize, col: usize, rows: usize, cols: usize) {
        for r in row..row + rows {
            for c in col + 1..col + cols {
                if self.down[r][c] == Slot::Empty {
                    self.down[r][c] = Slot::Inside;
                }
            }
        }
        for r in row + 1..row + rows {
            for c in col..col + cols {
                if self.across[r][c] == Slot::Empty {
                    self.across[r][c] = Slot::Inside;
                }
            }
        }
    }

    fn width(slot: &Slot) -> f32 {
        match slot {
            Slot::Border(e) => e.width,
            _ => 0.0,
        }
    }

    /// Half the widest border on each side of a box covering these cells:
    /// how much of it the box holds (`GetCellBorders`).
    fn halves(&self, row: usize, col: usize, rows: usize, cols: usize) -> [f32; 4] {
        let mut b = [0.0f32; 4];
        for c in col..col + cols {
            b[0] = b[0].max(Edges::width(&self.across[row][c]));
            b[2] = b[2].max(Edges::width(&self.across[row + rows][c]));
        }
        for r in row..row + rows {
            b[3] = b[3].max(Edges::width(&self.down[r][col]));
            b[1] = b[1].max(Edges::width(&self.down[r][col + cols]));
        }
        b.map(|w| w / 2.0)
    }
}

/// A row's sources as found: its element (None: cells straight in a group
/// or the table) and its cells.
struct RowSrc<'d> {
    el: Option<(&'d Element, Rc<Computed>)>,
    cells: Vec<(&'d Element, Rc<Computed>)>,
}

struct SectionSrc<'d> {
    el: Option<(&'d Element, Rc<Computed>)>,
    kind: Section,
    rows: Vec<RowSrc<'d>>,
}

/// A length's value in px, if it is one.
fn px_of(v: LengthPercentage) -> Option<f32> {
    let raw = v.into_raw();
    (raw.tag() == taffy::CompactLength::LENGTH_TAG).then(|| raw.value())
}

fn dim_px(v: Dimension) -> Option<f32> {
    let raw = v.into_raw();
    (raw.tag() == taffy::CompactLength::LENGTH_TAG).then(|| raw.value())
}

/// A row group's or a row's style as a table has it: with no margins or
/// padding, and in the separate model, no borders.
fn bare(s: &Computed, borders: bool) -> Computed {
    let mut s = s.clone();
    s.decls.retain(|k, _| {
        !(k.starts_with("margin") || k.starts_with("padding") || (!borders && k.starts_with("border") && (k.ends_with("Width") || k.ends_with("Style") || k.ends_with("Color") || k.ends_with("Radius") || k.starts_with("borderImage"))))
    });
    s
}

/// Without borders: a box whose borders the table draws (collapsed).
fn borderless(s: &Computed) -> Computed {
    let mut s = s.clone();
    s.decls.retain(|k, _| !(k.starts_with("border") && (k.ends_with("Width") || k.ends_with("Style") || k.ends_with("Color") || k.ends_with("Radius") || k.starts_with("borderImage"))));
    s
}

fn span(el: &Element, names: [&str; 2], max: usize) -> usize {
    if !matches!(el.t.as_str(), "td" | "th") {
        return 1;
    }
    names.iter().find_map(|n| el.attr(n)).and_then(|v| v.trim().parse::<i64>().ok()).map_or(1, |n| (n.max(0) as usize).min(max))
}

/// A cell's or a column's measures from its style, as given
/// (`InlineSizesFromStyle`): its width (made its border box), its least
/// and most, and a percentage.
struct Given {
    width: Option<f32>,
    min: Option<f32>,
    max: Option<f32>,
    percent: Option<f32>,
}

fn given(s: &Computed, viewport: (f32, f32), edges: f32) -> Given {
    let u = s.units(viewport);
    let content_box = s.get("boxSizing") == Some("content-box");
    let px = |k: &str| -> Option<f32> {
        let v = s.get(k)?;
        let l = super::css::length(v)?;
        if matches!(l, super::css::Length::Percent(_) | super::css::Length::Auto) {
            return None;
        }
        let v = l.px(&u, 0.0)?;
        Some(if content_box { v + edges } else { v.max(edges) })
    };
    let percent = s.get("width").and_then(super::css::length).and_then(|l| match l {
        super::css::Length::Percent(p) => Some(p),
        _ => None,
    });
    let mut g = Given { width: px("width"), min: px("minWidth"), max: px("maxWidth"), percent };
    if let (Some(min), Some(max)) = (g.min, g.max) {
        g.max = Some(max.max(min));
    }
    g
}

impl<'d> Builder<'d, '_> {
    /// Lays the parts of table `i` out in it (`kids`, its children): its
    /// rows and cells as items, laid out in its grid (`layout`, its own
    /// style, which this makes a grid). The items it holds come back.
    pub(super) fn table(&mut self, el: &'d Element, style: &Rc<Computed>, i: usize, kids: Vec<Child<'d>>, layout: &mut Style) -> Result<Vec<usize>, String> {
        let cant = |what: String| Err(format!("ngm can't lay out {what} yet"));
        // The table's children sorted into row groups of rows of cells,
        // with the groups and rows CSS makes for what isn't in one.
        let mut sections: Vec<SectionSrc<'d>> = Vec::new();
        let mut given_cols: Vec<Option<Measures>> = Vec::new();
        let mut col_boxes: Vec<(&'d Element, Rc<Computed>)> = Vec::new();
        for k in kids {
            match k {
                Child::Text(t, _) if t.chars().all(|c| c.is_ascii_whitespace()) => {}
                Child::Text(t, _) => return cant(format!("text straight in a table (\"{}\" in {}); put it in a cell (`<td>`)", t.trim().chars().take(30).collect::<String>(), describe(el))),
                Child::Element(e, s) => {
                    if s.display == Show::None {
                        continue;
                    }
                    match s.part {
                        Part::Caption => return cant(format!("a table's caption ({}); put it in an element before the table", describe(e))),
                        Part::Column | Part::ColumnGroup => {
                            self.columns(e, &s, &mut given_cols, &mut col_boxes)?;
                        }
                        Part::Group(kind) => {
                            let rows = self.rows(e, &s)?;
                            sections.push(SectionSrc { el: Some((e, s)), kind, rows });
                        }
                        Part::Row => {
                            let cells = self.cells(e, &s)?;
                            let row = RowSrc { el: Some((e, s)), cells };
                            match sections.last_mut() {
                                Some(sec) if sec.el.is_none() => sec.rows.push(row),
                                _ => sections.push(SectionSrc { el: None, kind: Section::Body, rows: vec![row] }),
                            }
                        }
                        Part::Cell => match sections.last_mut() {
                            Some(sec) if sec.el.is_none() && sec.rows.last().is_some_and(|r| r.el.is_none()) => sec.rows.last_mut().expect("a row").cells.push((e, s)),
                            Some(sec) if sec.el.is_none() => sec.rows.push(RowSrc { el: None, cells: vec![(e, s)] }),
                            _ => sections.push(SectionSrc { el: None, kind: Section::Body, rows: vec![RowSrc { el: None, cells: vec![(e, s)] }] }),
                        },
                        _ => return cant(format!("{} straight in a table; put it in a cell (`<td>`)", describe(e))),
                    }
                }
            }
        }
        for (e, s) in &col_boxes {
            if s.get("backgroundColor").and_then(super::css::color).is_some_and(|c| c[3] > 0.0) || s.get("backgroundImage").is_some_and(|v| v != "none") {
                return cant(format!("a table column's background ({}); give its cells the background", describe(e)));
            }
        }
        // The header first, the footer last (the first of each).
        let head = sections.iter().position(|s| s.kind == Section::Head);
        let foot = sections.iter().position(|s| s.kind == Section::Foot);
        let mut order: Vec<usize> = head.into_iter().collect();
        order.extend((0..sections.len()).filter(|&k| Some(k) != head && Some(k) != foot));
        order.extend(foot);

        // Where each cell goes: the next column free in its row, cells
        // spanning rows (within their group) taking theirs below.
        let mut placed: Vec<Vec<(usize, usize, usize, usize)>> = Vec::new();
        let mut row_count = 0;
        let mut column_count = 0;
        for &k in &order {
            let sec = &sections[k];
            let n = sec.rows.len();
            let mut taken: Vec<Vec<bool>> = vec![Vec::new(); n];
            let mut rows = Vec::new();
            for (r, row) in sec.rows.iter().enumerate() {
                let mut at = Vec::new();
                let mut c = 0;
                for (e, _) in &row.cells {
                    while taken[r].get(c).copied().unwrap_or(false) {
                        c += 1;
                    }
                    let colspan = span(e, ["colSpan", "colspan"], 1000).max(1);
                    let rowspan = match span(e, ["rowSpan", "rowspan"], 65534) {
                        0 => n - r,
                        s => s.min(n - r),
                    };
                    for rr in r..r + rowspan {
                        if taken[rr].len() < c + colspan {
                            taken[rr].resize(c + colspan, false);
                        }
                        for cc in c..c + colspan {
                            taken[rr][cc] = true;
                        }
                    }
                    at.push((row_count + r, c, rowspan, colspan));
                    column_count = column_count.max(c + colspan);
                    c += colspan;
                }
                rows.push(at);
            }
            row_count += n;
            placed.extend(rows);
        }
        let columns = column_count.max(1);
        given_cols.resize(columns, None);
        let collapse = style.collapse;
        let spacing = if collapse { (0.0, 0.0) } else { style.spacing };

        // Collapsed borders: the cells', then the rows', the groups', the
        // table's.
        let mut edges = collapse.then(|| Edges::new(row_count, columns));
        if let Some(edges) = &mut edges {
            let mut g = 0;
            for &k in &order {
                for row in &sections[k].rows {
                    for ((_, s), &(r, c, rs, cs)) in row.cells.iter().zip(&placed[g]) {
                        edges.merge(s, self.viewport, r, c, rs, cs);
                        edges.inside(r, c, rs, cs);
                    }
                    g += 1;
                }
            }
            let mut r = 0;
            for &k in &order {
                for row in &sections[k].rows {
                    if let Some((_, s)) = &row.el {
                        edges.merge(s, self.viewport, r, 0, 1, columns);
                    }
                    r += 1;
                }
            }
            let mut r = 0;
            for &k in &order {
                let n = sections[k].rows.len();
                if let Some((_, s)) = &sections[k].el
                    && n > 0
                {
                    edges.merge(s, self.viewport, r, 0, n, columns);
                }
                r += n;
            }
            if row_count > 0 {
                edges.merge(style, self.viewport, 0, 0, row_count, columns);
            }
            for row in &edges.across {
                for slot in row {
                    if let Slot::Border(e) = slot
                        && !matches!(&*e.style, "solid" | "hidden")
                    {
                        return cant(format!("collapsed table borders that are {} ({}); make them solid, or use `border-collapse: separate`", e.style, describe(el)));
                    }
                }
            }
            for row in &edges.down {
                for slot in row {
                    if let Slot::Border(e) = slot
                        && !matches!(&*e.style, "solid" | "hidden")
                    {
                        return cant(format!("collapsed table borders that are {} ({}); make them solid, or use `border-collapse: separate`", e.style, describe(el)));
                    }
                }
            }
        }

        // The table: a grid of its rows and columns, the spacing round
        // and between them; with collapsed borders, half of the outer
        // ones its border and no padding.
        layout.display = taffy::Display::Grid;
        layout.item_is_table = true;
        layout.grid_template_columns = vec![GridTemplateComponent::Single(auto()); columns];
        layout.grid_template_rows = vec![GridTemplateComponent::Single(auto()); row_count];
        layout.gap = Size { width: LengthPercentage::length(spacing.0), height: LengthPercentage::length(spacing.1) };
        if let Some(edges) = &edges {
            let b = if row_count > 0 { edges.halves(0, 0, row_count, columns) } else { [0.0; 4] };
            layout.border = taffy::Rect { top: LengthPercentage::length(b[0]), right: LengthPercentage::length(b[1]), bottom: LengthPercentage::length(b[2]), left: LengthPercentage::length(b[3]) };
            layout.padding = taffy::Rect::zero();
            self.items[i].style = Rc::new(borderless(style));
        } else if row_count > 0 {
            let add = |p: LengthPercentage, by: f32| -> LengthPercentage { px_of(p).map_or(p, |v| LengthPercentage::length(v + by)) };
            layout.padding = taffy::Rect { top: add(layout.padding.top, spacing.1), bottom: add(layout.padding.bottom, spacing.1), left: add(layout.padding.left, spacing.0), right: add(layout.padding.right, spacing.0) };
        }
        let table_valign = Align::of(style.get("verticalAlign")).unwrap_or(Align::Baseline);

        // The items: each group's box, its rows', their cells, laid out in
        // the table.
        let mut children = Vec::new();
        let mut cells = Vec::new();
        let mut row_boxes = Vec::new();
        let mut g = 0;
        let mut first_row = 0;
        let mut sections = sections;
        for &k in &order {
            let sec = std::mem::replace(&mut sections[k], SectionSrc { el: None, kind: Section::Body, rows: Vec::new() });
            let n = sec.rows.len();
            let group = match &sec.el {
                Some((e, s)) => {
                    let s = Rc::new(if collapse { borderless(&bare(s, true)) } else { bare(s, false) });
                    let it = self.items.len();
                    self.items.push(Item::new(Kind::Box, s, NodeId::from(0u64)));
                    self.items[it].of = e.i;
                    self.items[it].parent = Some(i);
                    children.push(it);
                    Some(it)
                }
                None => None,
            };
            let group_valign = sec.el.as_ref().and_then(|(_, s)| Align::of(s.get("verticalAlign"))).unwrap_or(table_valign);
            for row in sec.rows {
                let r = first_row + row_boxes.len() - first_row;
                let _ = r;
                let row_index = row_boxes.len();
                let holder = group.unwrap_or(i);
                let row_item = match &row.el {
                    Some((e, s)) => {
                        let s2 = Rc::new(if collapse { borderless(&bare(s, true)) } else { bare(s, false) });
                        let it = self.items.len();
                        self.items.push(Item::new(Kind::Box, s2, NodeId::from(0u64)));
                        self.items[it].of = e.i;
                        self.items[it].parent = Some(holder);
                        if group.is_none() {
                            children.push(it);
                        } else {
                            self.items[holder].children.push(it);
                        }
                        Some(it)
                    }
                    None => None,
                };
                // A <tr> straight in a table is middle-aligned (Chromium's
                // sheet: `table > tr`).
                let row_valign = match &row.el {
                    Some((e, s)) => Align::of(s.get("verticalAlign")).unwrap_or(if sec.el.is_none() && e.t == "tr" && el.t == "table" { Align::Middle } else { group_valign }),
                    None => group_valign,
                };
                let mut tallest: f32 = 0.0;
                for ((e, s), &(r, c, rs, cs)) in row.cells.iter().zip(&placed[g]) {
                    let parent = row_item.unwrap_or(holder);
                    self.cell_of_table = Some(*e as *const Element);
                    let cell = self.element(e, s.clone(), Some(parent))?;
                    let cs_style = &self.items[cell].style;
                    if cs_style.get("height").is_some_and(|v| v.contains('%')) {
                        return cant(format!("a table cell's height in a percentage ({})", describe(e)));
                    }
                    if cs_style.get("emptyCells") == Some("hide") && !collapse {
                        return cant(format!("cells hidden when empty (`empty-cells: hide`, {})", describe(e)));
                    }
                    let align = Align::of(cs_style.get("verticalAlign")).unwrap_or(row_valign);
                    let node = self.items[cell].node;
                    let mut cs_layout = self.taffy.style(node).map_err(|e| e.to_string())?.clone();
                    // A height given makes the row at least that tall; the
                    // cell is as tall as its row.
                    if rs == 1
                        && let Some(h) = dim_px(cs_layout.size.height)
                    {
                        let edges_h = |p: &taffy::Rect<LengthPercentage>| -> f32 { [p.top, p.bottom].into_iter().filter_map(px_of).sum() };
                        let bp = edges_h(&cs_layout.padding) + edges_h(&cs_layout.border);
                        tallest = tallest.max(if cs_layout.box_sizing == taffy::BoxSizing::ContentBox { h + bp } else { h.max(bp) });
                    }
                    cs_layout.size = Size::auto();
                    cs_layout.min_size = Size::auto();
                    cs_layout.max_size = Size::auto();
                    cs_layout.margin = taffy::Rect::zero();
                    cs_layout.align_self = None;
                    cs_layout.justify_self = None;
                    cs_layout.grid_row = Line { start: GridPlacement::from_line_index(r as i16 + 1), end: GridPlacement::from_span(rs as u16) };
                    cs_layout.grid_column = Line { start: GridPlacement::from_line_index(c as i16 + 1), end: GridPlacement::from_span(cs as u16) };
                    if let Some(edges) = &edges {
                        let b = edges.halves(r, c, rs, cs);
                        cs_layout.border = taffy::Rect { top: LengthPercentage::length(b[0]), right: LengthPercentage::length(b[1]), bottom: LengthPercentage::length(b[2]), left: LengthPercentage::length(b[3]) };
                        let st = Rc::new(borderless(&self.items[cell].style));
                        self.items[cell].style = st;
                    }
                    self.taffy.set_style(node, cs_layout).map_err(|e| e.to_string())?;
                    self.items[cell].cb = Some(Some(i));
                    self.moved.entry(Some(i)).or_default().push(node);
                    cells.push(Cell { item: cell, row: r, col: c, rowspan: rs, colspan: cs, align });
                    if row_item.is_none() && group.is_none() {
                        children.push(cell);
                    } else if row_item.is_none() {
                        self.items[holder].children.push(cell);
                    } else {
                        self.items[parent].children.push(cell);
                    }
                }
                // The row: a box across the table, at least as tall as
                // given (and its cells' heights).
                let row_s = row.el.as_ref().map(|(_, s)| s.clone());
                let height = match &row_s {
                    Some(s) if s.get("height").is_some_and(|v| v.contains('%')) => return cant(format!("a table row's height in a percentage ({})", describe(row.el.as_ref().expect("a row").0))),
                    Some(s) => s.get("height").and_then(super::css::length).and_then(|l| l.px(&s.units(self.viewport), 0.0)).unwrap_or(0.0),
                    None => 0.0,
                };
                let leaf = Style {
                    display: taffy::Display::Block,
                    min_size: Size { width: LengthPercentageAuto::auto(), height: LengthPercentageAuto::length(height.max(tallest)) },
                    grid_row: Line { start: GridPlacement::from_line_index(row_index as i16 + 1), end: GridPlacement::from_span(1) },
                    grid_column: Line { start: GridPlacement::from_line_index(1), end: GridPlacement::from_span(columns as u16) },
                    ..Default::default()
                };
                let node = self.taffy.new_leaf(leaf).map_err(|e| e.to_string())?;
                self.moved.entry(Some(i)).or_default().push(node);
                if let Some(it) = row_item {
                    self.items[it].node = node;
                    self.items[it].cb = Some(Some(i));
                    self.items[it].end = self.items.len();
                }
                row_boxes.push(row_item);
                g += 1;
            }
            if let Some(it) = group {
                let leaf = Style {
                    display: taffy::Display::Block,
                    grid_row: Line { start: GridPlacement::from_line_index(first_row as i16 + 1), end: GridPlacement::from_span(n.max(1) as u16) },
                    grid_column: Line { start: GridPlacement::from_line_index(1), end: GridPlacement::from_span(columns as u16) },
                    ..Default::default()
                };
                let node = self.taffy.new_leaf(leaf).map_err(|e| e.to_string())?;
                if n > 0 {
                    self.moved.entry(Some(i)).or_default().push(node);
                }
                self.items[it].node = node;
                self.items[it].cb = Some(Some(i));
                self.items[it].end = self.items.len();
            }
            first_row += n;
        }
        let fixed = style.get("tableLayout") == Some("fixed") && style.get("width").is_some_and(|w| w != "auto");
        self.tables.push(Table { item: i, columns, rows: row_count, cells, row_boxes, spacing, fixed, given: given_cols, edges });
        Ok(children)
    }

    /// Widths given by a `<col>` or a `<colgroup>` (a group's by its
    /// columns, else for as many columns as it spans).
    fn columns(&self, e: &'d Element, s: &Rc<Computed>, out: &mut Vec<Option<Measures>>, boxes: &mut Vec<(&'d Element, Rc<Computed>)>) -> Result<(), String> {
        boxes.push((e, s.clone()));
        let span = e.attr("span").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 1000);
        let measure = |s: &Computed| -> Option<Measures> {
            let g = given(s, self.viewport, 0.0);
            (g.width.is_some() || g.percent.is_some() || g.min.is_some()).then(|| Measures { min: g.min.unwrap_or(0.0), max: g.width.unwrap_or(0.0).max(g.min.unwrap_or(0.0)), percent: g.percent, constrained: g.width.is_some() })
        };
        if s.part == Part::ColumnGroup {
            let mut kids = Vec::new();
            self.kids(e, s, &mut kids)?;
            let cols: Vec<(&'d Element, Rc<Computed>)> = kids
                .into_iter()
                .filter_map(|k| match k {
                    Child::Element(c, cs) if cs.part == Part::Column && cs.display != Show::None => Some((c, cs)),
                    _ => None,
                })
                .collect();
            if !cols.is_empty() {
                for (c, cs) in cols {
                    self.columns(c, &cs, out, boxes)?;
                }
                return Ok(());
            }
        }
        for _ in 0..span {
            out.push(measure(s));
        }
        Ok(())
    }

    fn rows(&self, e: &'d Element, s: &Rc<Computed>) -> Result<Vec<RowSrc<'d>>, String> {
        let mut kids = Vec::new();
        self.kids(e, s, &mut kids)?;
        let mut rows: Vec<RowSrc<'d>> = Vec::new();
        for k in kids {
            match k {
                Child::Text(t, _) if t.chars().all(|c| c.is_ascii_whitespace()) => {}
                Child::Text(t, _) => return Err(format!("ngm can't lay out text straight in a table's row group yet (\"{}\" in {}); put it in a cell (`<td>`)", t.trim().chars().take(30).collect::<String>(), describe(e))),
                Child::Element(c, cs) => {
                    if cs.display == Show::None {
                        continue;
                    }
                    match cs.part {
                        Part::Row => {
                            let cells = self.cells(c, &cs)?;
                            rows.push(RowSrc { el: Some((c, cs)), cells });
                        }
                        Part::Cell => match rows.last_mut() {
                            Some(r) if r.el.is_none() => r.cells.push((c, cs)),
                            _ => rows.push(RowSrc { el: None, cells: vec![(c, cs)] }),
                        },
                        _ => return Err(format!("ngm can't lay out {} straight in a table's row group yet; put it in a cell (`<td>`) in a row", describe(c))),
                    }
                }
            }
        }
        Ok(rows)
    }

    fn cells(&self, e: &'d Element, s: &Rc<Computed>) -> Result<Vec<(&'d Element, Rc<Computed>)>, String> {
        let mut kids = Vec::new();
        self.kids(e, s, &mut kids)?;
        let mut cells = Vec::new();
        for k in kids {
            match k {
                Child::Text(t, _) if t.chars().all(|c| c.is_ascii_whitespace()) => {}
                Child::Text(t, _) => return Err(format!("ngm can't lay out text straight in a table row yet (\"{}\" in {}); put it in a cell (`<td>`)", t.trim().chars().take(30).collect::<String>(), describe(e))),
                Child::Element(c, cs) => {
                    if cs.display == Show::None {
                        continue;
                    }
                    if cs.part != Part::Cell {
                        return Err(format!("ngm can't lay out {} straight in a table row yet; put it in a cell (`<td>`)", describe(c)));
                    }
                    cells.push((c, cs));
                }
            }
        }
        Ok(cells)
    }

    /// Sizes table `t`'s columns from what its cells hold, before the page
    /// is laid out: each cell measured at its narrowest and widest, the
    /// columns' constraints made from them, and the grid told how to share
    /// a width out among them.
    pub(super) fn size_table(&mut self, text: &mut Text, t: usize) -> Result<(), String> {
        let table = &self.tables[t];
        let (i, columns, spacing, fixed) = (table.item, table.columns, table.spacing, table.fixed);
        let cells: Vec<(usize, usize, usize, usize)> = table.cells.iter().map(|c| (c.item, c.row, c.col, c.colspan)).collect();
        let given_cols = table.given.clone();
        let mut cols: Vec<Column> = given_cols.iter().map(|g| g.as_ref().map(Column::given).unwrap_or_default()).collect();
        let mut per_column: Vec<Option<Measures>> = vec![None; columns];
        let mut spanning: Vec<(Measures, usize, usize)> = Vec::new();
        for &(cell, row, col, colspan) in &cells {
            // A fixed table goes by its first row alone.
            if fixed && row != 0 {
                continue;
            }
            let node = self.items[cell].node;
            let mut laid = |b: &mut Builder, room: AvailableSpace| -> Result<taffy::Layout, String> {
                let items = &b.items;
                let viewport = b.viewport;
                b.taffy
                    .compute_layout_with_measure(node, Size { width: room, height: AvailableSpace::MaxContent }, |inputs, _id, ctx, style, floats| super::leaf(text, items, viewport, inputs, ctx, style, floats))
                    .map_err(|e| e.to_string())?;
                b.taffy.layout(node).map(|l| *l).map_err(|e| e.to_string())
            };
            let (min_l, max_l) = if fixed { (None, None) } else { (Some(laid(self, AvailableSpace::MinContent)?), Some(laid(self, AvailableSpace::MaxContent)?)) };
            let edges = max_l.map_or(0.0, |l| l.padding.left + l.padding.right + l.border.left + l.border.right);
            let g = given(&self.items[cell].style, self.viewport, edges);
            // `CreateCellInlineConstraint`.
            let mut min = if fixed { 0.0 } else { min_l.map_or(0.0, |l| l.size.width).max(g.min.unwrap_or(0.0)) };
            let mut content_max = g.width.unwrap_or_else(|| max_l.map_or(0.0, |l| l.size.width));
            if let Some(m) = g.max {
                content_max = content_max.min(m);
                min = min.min(m);
            }
            let m = Measures { min, max: min.max(content_max), percent: g.percent, constrained: g.width.is_some() };
            if colspan == 1 {
                match &mut per_column[col] {
                    Some(old) => old.encompass(&m),
                    slot => *slot = Some(m),
                }
            } else {
                spanning.push((m, col, colspan));
            }
        }
        for (c, m) in cols.iter_mut().zip(&per_column) {
            if let Some(m) = m {
                if fixed && c.constrained {
                    continue;
                }
                c.encompass(m);
            }
        }
        spanning.sort_by_key(|&(_, col, span)| (span, col));
        for (m, col, span) in spanning {
            let end = (col + span).min(columns);
            if fixed {
                // Shared equally among the columns it spans that have no width.
                if m.constrained {
                    let each = (m.max - spacing.0 * (span - 1) as f32).max(0.0) / span as f32;
                    for c in &mut cols[col..end] {
                        if !c.constrained {
                            *c = Column { min: Some(0.0), max: Some(each), percent: None, constrained: true };
                        }
                    }
                }
            } else {
                spread(&m, &mut cols[col..end], spacing.0);
            }
        }
        // Percentages add up to 100% at most.
        let mut total = 0.0;
        for c in &mut cols {
            if let Some(p) = c.percent {
                if !fixed && p + total > 100.0 {
                    c.percent = Some((100.0 - total).max(0.0));
                }
                total += c.percent.unwrap_or(0.0);
            }
            c.min.get_or_insert(0.0);
            c.max.get_or_insert(0.0);
        }
        if fixed && total > 100.0 {
            for c in &mut cols {
                if let Some(p) = c.percent {
                    c.percent = Some(p * 100.0 / total);
                }
            }
        }
        let (min, max) = grid_min_max(&cols, fixed);
        let gaps = spacing.0 * (columns.saturating_sub(1)) as f32;
        let node = self.items[i].node;
        let mut layout = self.taffy.style(node).map_err(|e| e.to_string())?.clone();
        // Never narrower than its columns can be.
        let edges = |r: &taffy::Rect<LengthPercentage>| -> f32 { [r.left, r.right].into_iter().filter_map(px_of).sum() };
        let least = min + gaps + edges(&layout.padding) + edges(&layout.border);
        if !layout.size.width.is_auto() {
            let raw = layout.min_size.width.into_raw();
            let given_min = if raw.tag() == taffy::CompactLength::LENGTH_TAG { raw.value() } else { 0.0 };
            layout.min_size.width = LengthPercentageAuto::length(given_min.max(least));
        }
        let shared = Arc::new(cols);
        layout.table_columns = Some(TableColumns {
            min,
            max,
            gaps,
            sizes: Arc::new(move |target| if fixed { distribute_fixed(target, &shared) } else { distribute_auto(target, &shared, true) }),
        });
        self.taffy.set_style(node, layout).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// After the page is laid out: how far each cell's content moves down in
/// it (`vertical-align`), by the cell's item; and each row's baseline,
/// from its top, by table and row.
pub(super) fn aligned(b: &Builder, text: &mut Text) -> Result<(HashMap<usize, f32>, HashMap<(usize, usize), f32>), String> {
    let mut shift = HashMap::new();
    let mut baselines = HashMap::new();
    for (t, table) in b.tables.iter().enumerate() {
        // Each cell's content: how tall it is and where its first line's
        // baseline is, from the cell's top.
        let mut found = Vec::with_capacity(table.cells.len());
        for cell in &table.cells {
            let l = *b.taffy.layout(b.items[cell.item].node).map_err(|e| e.to_string())?;
            let top = l.padding.top + l.border.top;
            let mut bottom = top;
            for &c in &b.items[cell.item].children {
                let it = &b.items[c];
                if matches!(it.style.get("position"), Some("absolute" | "fixed")) || it.cb.is_some() {
                    continue;
                }
                let cl = b.taffy.layout(it.node).map_err(|e| e.to_string())?;
                bottom = bottom.max(cl.location.y + cl.size.height + cl.margin.bottom);
            }
            let content = bottom - top;
            let baseline = super::first_baseline(b, text, cell.item)?.map_or(bottom, |y| y as f32);
            found.push((l, content, baseline));
        }
        // A row's baseline: its baseline-aligned cells' lowest; with none,
        // the bottom of the content box of the cell nearest its bottom.
        for r in 0..table.rows {
            let mut ascent: Option<f32> = None;
            let mut fallback: Option<f32> = None;
            let mut height: f32 = 0.0;
            for (cell, (l, _, baseline)) in table.cells.iter().zip(&found) {
                if cell.row != r {
                    continue;
                }
                if cell.rowspan == 1 {
                    height = height.max(l.size.height);
                }
                if cell.align == Align::Baseline {
                    ascent = Some(ascent.map_or(*baseline, |a| a.max(*baseline)));
                } else {
                    let end = l.padding.bottom + l.border.bottom;
                    fallback = Some(fallback.map_or(end, |f| f.min(end)));
                }
            }
            if let Some(Some(row)) = table.row_boxes.get(r) {
                height = b.taffy.layout(b.items[*row].node).map_err(|e| e.to_string())?.size.height;
            }
            let baseline = ascent.or(fallback.map(|f| (height - f).max(0.0))).unwrap_or(0.0);
            baselines.insert((t, r), baseline);
        }
        for (cell, (l, content, baseline)) in table.cells.iter().zip(&found) {
            let free = l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom - content;
            let dy = match cell.align {
                Align::Top => 0.0,
                Align::Middle => free.max(0.0) / 2.0,
                Align::Bottom => free.max(0.0),
                Align::Baseline => baselines.get(&(t, cell.row)).map_or(0.0, |r| r - baseline),
            };
            if dy != 0.0 {
                shift.insert(cell.item, dy);
            }
        }
    }
    Ok((shift, baselines))
}

/// A table's baseline, from its top: its first row's.
pub(super) fn baseline(b: &Builder, text: &mut Text, i: usize) -> Result<Option<f64>, String> {
    let Some(t) = b.tables.iter().position(|t| t.item == i) else { return Ok(None) };
    let table = &b.tables[t];
    if table.rows == 0 {
        return Ok(None);
    }
    let (_, rows) = aligned_one(b, text, t)?;
    // The first row's top: its box's, or its cells'.
    let top = match table.row_boxes.first() {
        Some(Some(row)) => b.taffy.layout(b.items[*row].node).map_err(|e| e.to_string())?.location.y,
        _ => match table.cells.iter().find(|c| c.row == 0) {
            Some(c) => b.taffy.layout(b.items[c.item].node).map_err(|e| e.to_string())?.location.y,
            None => return Ok(None),
        },
    };
    Ok(Some((top + rows) as f64))
}

/// `aligned` for one table: its first row's baseline.
fn aligned_one(b: &Builder, text: &mut Text, t: usize) -> Result<(HashMap<usize, f32>, f32), String> {
    let table = &b.tables[t];
    let mut ascent: Option<f32> = None;
    let mut fallback: Option<f32> = None;
    let mut height: f32 = 0.0;
    for cell in table.cells.iter().filter(|c| c.row == 0) {
        let l = *b.taffy.layout(b.items[cell.item].node).map_err(|e| e.to_string())?;
        if cell.rowspan == 1 {
            height = height.max(l.size.height);
        }
        if cell.align == Align::Baseline {
            let top = l.padding.top + l.border.top;
            let mut bottom = top;
            for &c in &b.items[cell.item].children {
                let it = &b.items[c];
                if matches!(it.style.get("position"), Some("absolute" | "fixed")) || it.cb.is_some() {
                    continue;
                }
                let cl = b.taffy.layout(it.node).map_err(|e| e.to_string())?;
                bottom = bottom.max(cl.location.y + cl.size.height + cl.margin.bottom);
            }
            let baseline = super::first_baseline(b, text, cell.item)?.map_or(bottom, |y| y as f32);
            ascent = Some(ascent.map_or(baseline, |a| a.max(baseline)));
        } else {
            let end = l.padding.bottom + l.border.bottom;
            fallback = Some(fallback.map_or(end, |f| f.min(end)));
        }
    }
    if let Some(Some(row)) = table.row_boxes.first() {
        height = b.taffy.layout(b.items[*row].node).map_err(|e| e.to_string())?.size.height;
    }
    Ok((HashMap::new(), ascent.or(fallback.map(|f| (height - f).max(0.0))).unwrap_or(0.0)))
}

/// What the painter draws of tables beyond their boxes.
#[derive(Default)]
pub struct Paint {
    /// For a row or a row group: where its cells are, in its box. Its
    /// background is painted only there (Chromium paints it with each
    /// cell's).
    pub cells: HashMap<usize, Vec<[f32; 4]>>,
    /// For a table with collapsed borders: its borders as rectangles in
    /// its box (left, top, right, bottom), with their colors.
    pub borders: HashMap<usize, Vec<([f32; 4], super::css::Rgba)>>,
}

pub(super) fn painted(b: &Builder) -> Result<Paint, String> {
    let mut out = Paint::default();
    for table in &b.tables {
        let layout = |i: usize| b.taffy.layout(b.items[i].node).map(|l| *l).map_err(|e| e.to_string());
        for cell in &table.cells {
            let l = layout(cell.item)?;
            let mut up = b.items[cell.item].parent;
            // Its row, and the row's group.
            for _ in 0..2 {
                let Some(p) = up.filter(|&p| p != table.item) else { break };
                let at = layout(p)?.location;
                let (x, y) = (l.location.x - at.x, l.location.y - at.y);
                out.cells.entry(p).or_default().push([x, y, x + l.size.width, y + l.size.height]);
                up = b.items[p].parent;
            }
        }
        let Some(edges) = &table.edges else { continue };
        if table.rows == 0 {
            continue;
        }
        // Where the lines between columns and rows are, from the cells.
        let mut xs: Vec<Option<f32>> = vec![None; table.columns + 1];
        let mut ys: Vec<Option<f32>> = vec![None; table.rows + 1];
        for cell in &table.cells {
            let l = layout(cell.item)?;
            xs[cell.col] = Some(l.location.x);
            xs[cell.col + cell.colspan] = Some(l.location.x + l.size.width);
            ys[cell.row] = Some(l.location.y);
            ys[cell.row + cell.rowspan] = Some(l.location.y + l.size.height);
        }
        for (r, row) in table.row_boxes.iter().enumerate() {
            if let Some(row) = row {
                let l = layout(*row)?;
                ys[r] = Some(l.location.y);
                ys[r + 1] = Some(l.location.y + l.size.height);
            }
        }
        let fill = |v: &mut Vec<Option<f32>>| {
            for k in 1..v.len() {
                if v[k].is_none() {
                    v[k] = v[k - 1];
                }
            }
        };
        fill(&mut xs);
        fill(&mut ys);
        let (Some(xs), Some(ys)) = (xs.into_iter().collect::<Option<Vec<f32>>>(), ys.into_iter().collect::<Option<Vec<f32>>>()) else { continue };
        let mut rects = Vec::new();
        let w = |s: &Slot| Edges::width(s);
        for (r, row) in edges.across.iter().enumerate() {
            for (c, slot) in row.iter().enumerate() {
                let Slot::Border(e) = slot else { continue };
                if e.width <= 0.0 {
                    continue;
                }
                // Out to the middle of the borders down at each end.
                let end = |c: usize| [r.checked_sub(1).map(|r| w(&edges.down[r][c])), edges.down.get(r).map(|d| w(&d[c]))].into_iter().flatten().fold(0.0f32, f32::max);
                rects.push(([xs[c] - end(c) / 2.0, ys[r] - e.width / 2.0, xs[c + 1] + end(c + 1) / 2.0, ys[r] + e.width / 2.0], e.color));
            }
        }
        for (r, row) in edges.down.iter().enumerate() {
            for (c, slot) in row.iter().enumerate() {
                let Slot::Border(e) = slot else { continue };
                if e.width <= 0.0 {
                    continue;
                }
                rects.push(([xs[c] - e.width / 2.0, ys[r], xs[c] + e.width / 2.0, ys[r + 1]], e.color));
            }
        }
        out.borders.insert(table.item, rects);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto(min: f32, max: f32) -> Column {
        Column { min: Some(min), max: Some(max), percent: None, constrained: false }
    }

    #[test]
    fn columns_share_width_as_chromium_does() {
        let cols = [auto(10.0, 100.0), auto(20.0, 40.0)];
        // At most: each its most.
        assert_eq!(distribute_auto(140.0, &cols, true), vec![100.0, 40.0]);
        // Between: each grows from its least by what it would gain.
        let s = distribute_auto(90.0, &cols, true);
        assert!((s[0] - (10.0 + 60.0 * 90.0 / 110.0)).abs() < 1e-3 && (s[1] - (20.0 + 60.0 * 20.0 / 110.0)).abs() < 1e-3, "{s:?}");
        // Past the most: in proportion to it.
        let s = distribute_auto(280.0, &cols, true);
        assert!((s[0] - 200.0).abs() < 1e-3 && (s[1] - 80.0).abs() < 1e-3, "{s:?}");
        // A fixed column stays as given while auto ones grow.
        let cols = [Column { min: Some(10.0), max: Some(50.0), percent: None, constrained: true }, auto(10.0, 30.0)];
        assert_eq!(distribute_auto(200.0, &cols, true), vec![50.0, 150.0]);
        // A percentage of the width.
        let cols = [Column { min: Some(10.0), max: Some(10.0), percent: Some(50.0), constrained: false }, auto(10.0, 30.0)];
        assert_eq!(distribute_auto(200.0, &cols, true), vec![100.0, 100.0]);
        // A fixed table: the rest shared equally.
        let cols = [Column { min: Some(0.0), max: Some(100.0), percent: None, constrained: true }, auto(0.0, 0.0), auto(0.0, 0.0)];
        assert_eq!(distribute_fixed(400.0, &cols), vec![100.0, 150.0, 150.0]);
    }

    #[test]
    fn grid_min_and_max() {
        let cols = [auto(10.0, 100.0), Column { min: Some(20.0), max: Some(20.0), percent: Some(50.0), constrained: false }];
        // The percentage column wants half: the other's 100 is the rest.
        assert_eq!(grid_min_max(&cols, false), (30.0, 200.0));
    }
}
