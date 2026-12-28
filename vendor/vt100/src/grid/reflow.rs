use super::{Grid, Pos, Size};
use crate::{row::Row, Cell};
use std::collections::VecDeque;

impl Grid {
    pub(crate) fn jump_prompt(&mut self, older: bool) {
        let current = self.scrollback.len() - self.scrollback_offset;
        let target = if older {
            self.scrollback.range(..current).rposition(|row| row.prompt)
        } else {
            self.scrollback
                .iter()
                .enumerate()
                .skip(current + 1)
                .find(|(_, row)| row.prompt)
                .map(|(i, _)| i)
                .or(Some(self.scrollback.len()))
        };
        if let Some(i) = target {
            self.scrollback_offset = self.scrollback.len() - i;
        }
    }

    pub(crate) fn limit_history(&mut self, limit: usize) {
        self.scrollback_len = limit;
        let remove = self.scrollback.len().saturating_sub(limit);
        self.scrollback.drain(..remove);
        self.scrollback_offset = self.scrollback_offset.min(limit);
    }

    pub(crate) fn first_retained(&self) -> usize {
        self.shifted - self.scrollback.len()
    }

    pub(crate) fn retained_row(&self, index: usize) -> Option<&Row> {
        if index < self.shifted {
            self.scrollback.get(index.checked_sub(self.first_retained())?)
        } else {
            self.rows.get(index - self.shifted)
        }
    }

    // Map buffer-relative marks through the same packing pass as the cursor.
    pub(crate) fn reflow(&mut self, size: Size, marks: &mut [Option<(usize, u16)>]) {
        if self.size == size {
            return;
        }
        if self.scroll_region_active() || size.cols < 2 || self.rows.is_empty() {
            self.set_size(size);
            marks.fill(None);
            return;
        }
        let height = usize::from(size.rows);
        let old_top = self.scrollback.len() - self.scrollback_offset;
        let absolute = |p: Pos| (self.scrollback.len() + usize::from(p.row), p.col);
        let cursor = absolute(self.pos);
        let saved = absolute(self.saved_pos);
        let mut targets = vec![cursor, saved, (old_top, 0)];
        targets.extend(
            marks
                .iter()
                .map(|m| m.and_then(|(r, c)| r.checked_sub(self.first_retained()).map(|i| (i, c)))
                    .unwrap_or((usize::MAX, 0))),
        );
        let mut mapped = vec![None; targets.len()];
        let blank = Cell::new();
        // Do not turn unused space below the prompt into scrollback.
        while self.rows.len() > usize::from(self.pos.row) + 1
            && self.rows.last().is_some_and(|row| {
                !row.wrapped() && (0..self.size.cols).all(|c| row.get(c) == Some(&blank))
            })
        {
            self.rows.pop();
        }
        let mut rows = VecDeque::new();
        let mut dropped = 0;
        let mut next = Row::new(size.cols);
        let mut x = 0;
        let push = |row: Row, rows: &mut VecDeque<Row>, dropped: &mut usize| {
            rows.push_back(row);
            if rows.len() > self.scrollback_len + height {
                rows.pop_front();
                *dropped += 1;
            }
        };
        let input = std::mem::take(&mut self.scrollback)
            .into_iter()
            .chain(std::mem::take(&mut self.rows));
        for (index, row) in input.enumerate() {
            next.prompt |= row.prompt;
            if row.prompt || row.input.is_some() {
                next.input = row.input.filter(|&(c, _)| c < size.cols);
                next.result = row.result;
            }
            // History keeps its old width after a resize that did not reflow.
            let mut len = row.cols();
            while len > 0 && row.get(len - 1) == Some(&blank) {
                len -= 1;
            }
            if index == cursor.0 {
                len = len.max(cursor.1.min(self.size.cols));
            }
            let mut c = 0;
            while c < len {
                let cell = row.get(c).unwrap();
                let wide = cell.is_wide() && c + 1 < len;
                let width = if wide { 2 } else { 1 };
                if size.cols - x < width {
                    next.wrap(true);
                    push(next, &mut rows, &mut dropped);
                    next = Row::new(size.cols);
                    x = 0;
                }
                for (m, &(r, col)) in targets.iter().enumerate() {
                    if r == index && col >= c && col < c + width {
                        mapped[m] = Some((rows.len() + dropped, x + (col - c)));
                    }
                }
                for j in 0..width {
                    *next.get_mut(x + j).unwrap() = row.get(c + j).unwrap().clone();
                }
                if let Some((_,url))=row.links.iter().find(|(col,_)|*col==c) {
                    next.links.push((x,url.clone()));
                }
                c += width;
                x += width;
            }
            for (m, &(r, col)) in targets.iter().enumerate() {
                if r == index && col >= len {
                    mapped[m] = Some((
                        rows.len() + dropped,
                        x.saturating_add(col - len).min(size.cols),
                    ));
                }
            }
            if !row.wrapped() {
                push(next, &mut rows, &mut dropped);
                next = Row::new(size.cols);
                x = 0;
            }
        }
        if x != 0 {
            push(next, &mut rows, &mut dropped);
        }
        let split = rows.len().saturating_sub(height);
        let base = split + dropped;
        let position = |p: Option<(usize, u16)>| {
            p.map_or(Pos::default(), |(r, col)| Pos {
                row: r.saturating_sub(base).min(height - 1) as u16,
                col,
            })
        };
        self.pos = position(mapped[0]);
        self.saved_pos = position(mapped[1]);
        self.saved_pos.col = self.saved_pos.col.min(size.cols - 1);
        self.rows = rows.split_off(split).into();
        self.scrollback = rows;
        if self.scrollback_offset > 0 {
            self.scrollback_offset = base
                .saturating_sub(mapped[2].unwrap_or_default().0)
                .min(split);
        }
        // Repacking assigns new indices, including rows above and below the viewport.
        self.shifted = base;
        for (dest, src) in marks.iter_mut().zip(&mapped[3..]) {
            *dest = src.filter(|&(r, _)| r >= dropped)
                .map(|(r, c)| (r, c.min(size.cols - 1)));
        }
        self.size = size;
        self.scroll_bottom = size.rows - 1;
        self.rows.resize_with(height, || Row::new(size.cols));
    }
}
