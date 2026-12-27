//! Small documents, written as a test needs them.

/// One with these objects, numbered from 1: the first is its catalog.
pub fn file(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut file = b"%PDF-1.7\n".to_vec();
    let mut places = Vec::new();
    for (number, object) in (1..).zip(objects) {
        places.push(file.len());
        file.extend(format!("{number} 0 obj\n").bytes());
        file.extend(object);
        file.extend(b"\nendobj\n");
    }
    let table = file.len();
    file.extend(format!("xref\n0 {}\n0000000000 65535 f \n", places.len() + 1).bytes());
    for place in &places {
        file.extend(format!("{place:010} 00000 n \n").bytes());
    }
    let end =
        format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n", places.len() + 1);
    file.extend(end.bytes());
    file
}

/// An object with bytes of its own, `about` being what else there is to say.
pub fn stream(about: &str, bytes: &[u8]) -> Vec<u8> {
    let mut object = format!("<<{about}/Length {}>>stream\n", bytes.len()).into_bytes();
    object.extend(bytes);
    object.extend(b"\nendstream");
    object
}

/// One with a page for each of `drawn`, all of one size in points. `more` are
/// objects from number 3 on, and `resources` names them; `/F` is Helvetica,
/// unless those have fonts of their own.
pub fn pages(size: (u32, u32), drawn: &[&str], resources: &str, more: &[Vec<u8>]) -> Vec<u8> {
    let first = 3 + more.len();
    let font = "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>";
    let font = if resources.contains("/Font<<") { "" } else { font };
    let kids: String = (0..drawn.len()).map(|at| format!("{} 0 R ", first + at * 2)).collect();
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        format!("<</Type/Pages/Count {}/Kids[{kids}]>>", drawn.len()).into_bytes(),
    ];
    objects.extend_from_slice(more);
    for (at, drawn) in drawn.iter().enumerate() {
        let (width, height) = size;
        let page = format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 {width} {height}]/Contents {} 0 R\
             /Resources<<{font}{resources}>>>>",
            first + at * 2 + 1
        );
        objects.push(page.into_bytes());
        objects.push(stream("", drawn.as_bytes()));
    }
    file(&objects)
}

/// One with these words, a line each, on every page.
pub fn words(size: (u32, u32), pages: &[&[&str]]) -> Vec<u8> {
    let drawn: Vec<String> = pages
        .iter()
        .map(|lines| {
            let lines = lines.iter().map(|line| format!("({line}) Tj 0 -20 Td "));
            format!("BT /F 12 Tf 20 {} Td {}ET", size.1 - 30, lines.collect::<String>())
        })
        .collect();
    self::pages(size, &drawn.iter().map(|page| &**page).collect::<Vec<_>>(), "", &[])
}
