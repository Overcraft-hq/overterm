//! A list as text: for a spreadsheet, or for the clipboard. The cells are
//! those that are drawn, so what is masked there is masked here.

use crate::column::{Column, PortColumn};
use crate::list::Item;
use crate::page::Section;
use crate::ports::PortRow;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Text {
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
}

impl Text {
    /// The processes and the containers as they are listed. A group's own line
    /// isn't one, and neither is the picture a column.
    pub fn of_processes<'a>(items: impl IntoIterator<Item = &'a Item>, columns: &[Column]) -> Self {
        let columns: Vec<Column> =
            columns.iter().copied().filter(|column| *column != Column::History).collect();
        let row = |item: &Item| match item {
            Item::Process(line) => Some(
                columns.iter().map(|column| column.cell(&line.row).unwrap_or_default()).collect(),
            ),
            Item::Container(container) => {
                Some(columns.iter().map(|column| container.cell(*column)).collect())
            }
            Item::Group(_) | Item::More { .. } => None,
        };
        let rows = items.into_iter().filter_map(row).collect();
        Self { columns: columns.iter().map(|column| column.title()).collect(), rows }
    }

    pub fn of_ports<'a>(
        rows: impl IntoIterator<Item = &'a PortRow>,
        columns: &[PortColumn],
    ) -> Self {
        let row = |row: &PortRow| columns.iter().map(|column| column.cell(row)).collect();
        Self {
            columns: columns.iter().map(|column| column.title()).collect(),
            rows: rows.into_iter().map(row).collect(),
        }
    }

    /// What a spreadsheet takes from the clipboard.
    pub fn tabs(&self) -> String {
        let cell = |cell: &str| inert(cell).replace(['\t', '\n', '\r'], " ");
        let line = |cells: Vec<String>| cells.join("\t");
        let titles = line(self.columns.iter().map(|title| cell(title)).collect());
        let rows = self.rows.iter().map(|row| line(row.iter().map(|text| cell(text)).collect()));
        std::iter::once(titles).chain(rows).collect::<Vec<_>>().join("\n")
    }

    /// RFC 4180.
    pub fn commas(&self) -> String {
        let cell = |cell: &str| {
            let cell = inert(cell);
            if cell.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", cell.replace('"', "\"\""))
            } else {
                cell
            }
        };
        let line = |cells: Vec<String>| cells.join(",") + "\n";
        let titles = line(self.columns.iter().map(|title| cell(title)).collect());
        let rows = self.rows.iter().map(|row| line(row.iter().map(|text| cell(text)).collect()));
        std::iter::once(titles).chain(rows).collect()
    }
}

/// `activity-listening.csv`.
pub fn file_name(section: Section) -> String {
    format!("activity-{}.csv", section.word())
}

/// A process is called what its author likes, and a spreadsheet runs a cell
/// that begins like a formula: with a `'` before it, it is text.
fn inert(cell: &str) -> String {
    let is_run = match cell.chars().next() {
        Some('=' | '+' | '@' | '\t' | '\r') => true,
        Some('-') => cell.len() > 1 && cell.parse::<f64>().is_err(),
        _ => false,
    };
    if is_run { format!("'{cell}") } else { cell.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::Program;
    use crate::page::View;
    use crate::page::tests::{Shown, small};

    #[test]
    fn a_list_is_written_as_it_is_drawn() {
        let mut shown = Shown::new(small());
        shown.computer.add(Program::new(1_105, 1_101, "=acme()").on(3));
        let page = shown.page(&View { filter: "tab:web".into(), ..View::default() });
        let columns = [Column::Name, Column::History, Column::Pid, Column::Ports, Column::Command];
        let text = Text::of_processes(&page.items, &columns);
        assert_eq!(text.columns, ["Name", "PID", "Listening", "Command"]);
        let commas = text.commas();
        assert!(commas.starts_with("Name,PID,Listening,Command\n"));
        let server = "node,1102,:5173,node acme-vite.js --port 5173 --password ••••••\n";
        assert!(commas.contains(server), "{commas}");
        assert!(commas.contains("\n'=acme(),1105,,"), "{commas}");
        assert!(!commas.contains("fake-secret-7"));
        assert!(text.tabs().starts_with("Name\tPID\tListening\tCommand\n"));

        let ports = Text::of_ports(&page.ports, &[PortColumn::Port, PortColumn::Process]);
        assert_eq!(ports.tabs().lines().next(), Some("Port\tProcess"));
        assert_eq!(file_name(Section::LeftBehind), "activity-leftBehind.csv");
    }

    #[test]
    fn a_cell_is_text_whatever_it_begins_with() {
        for (cell, written) in
            [("=1+1", "'=1+1"), ("-5", "-5"), ("-", "-"), ("-rm", "'-rm"), ("", ""), ("a", "a")]
        {
            assert_eq!(inert(cell), written);
        }
        let row = vec!["say \"hi\", twice".into(), "two\nlines".into()];
        let text = Text { columns: vec!["A", "B"], rows: vec![row] };
        assert_eq!(text.commas(), "A,B\n\"say \"\"hi\"\", twice\",\"two\nlines\"\n");
        assert_eq!(text.tabs(), "A\tB\nsay \"hi\", twice\ttwo lines");
    }
}
