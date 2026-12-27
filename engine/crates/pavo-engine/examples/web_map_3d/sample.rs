//! Khu dân cư tưởng tượng cho bản cửa sổ và cho test, giống dữ liệu mà `index.html` tạo.

/// Mép trái và bề rộng (mét) của năm lô liền nhau, đủ ba cỡ nhà; mỗi dãy lặp lại bốn lần.
const LOTS: [(f64, f64); 5] = [(0.0, 4.0), (4.5, 4.0), (9.0, 5.5), (15.0, 5.5), (21.0, 8.5)];

/// JSON của `count` lô: từng dãy 20 lô, hai dãy một đường, kèm vài nhãn.
pub fn json(count: usize) -> String {
    let lots: Vec<String> = (0..count)
        .map(|index| {
            let (column, row) = (index % 20, index / 20);
            let letter = char::from(b'A' + (row % 26) as u8);
            let round = match row / 26 {
                0 => String::new(),
                round => round.to_string(),
            };
            let (left, width) = LOTS[column % 5];
            let x = left + (column / 5 * 30 + column / 10 * 8) as f64;
            let y = row * 18 + row / 2 * 8;
            let state = ["free", "held", "sold"][(index * 7 + row) % 3];
            format!(
                r#"{{"id":"{letter}{round}-{}","x":{x},"y":{y},"w":{width},"h":17,"state":"{state}"}}"#,
                column + 1
            )
        })
        .collect();
    format!(
        r#"{{"lots":[{}],"labels":[
            {{"text":"Bến Suối · Trạm y tế","x":30,"y":39.5,"size":5}},
            {{"text":"Trung tâm","x":97,"y":39.5,"size":5}},
            {{"text":"Bờ sông","x":63.5,"y":8.5,"size":3}},
            {{"text":"Khu công nghiệp","x":63.5,"y":64,"size":4}}
        ]}}"#,
        lots.join(",")
    )
}
