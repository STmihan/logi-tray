use crate::data::g435::BATTERY_TABLE_POINTS;

const PERCENT_STEP: u8 = 10;
const EMPTY_PERCENT: u8 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurvePoint {
    pub millivolts: u16,
    pub percent: u8,
}

pub fn from_headset_table(table: &[u16; BATTERY_TABLE_POINTS]) -> Result<Vec<CurvePoint>, String> {
    if table.windows(2).any(|pair| pair[1] <= pair[0]) {
        return Err(format!(
            "headset battery table is not strictly rising: {table:?}"
        ));
    }
    let percent_at = |index: usize| {
        if index == 0 {
            EMPTY_PERCENT
        } else {
            (index as u8 + 1) * PERCENT_STEP
        }
    };
    Ok(table
        .iter()
        .enumerate()
        .rev()
        .map(|(index, &millivolts)| CurvePoint {
            millivolts,
            percent: percent_at(index),
        })
        .collect())
}

pub fn percent_for(points: &[CurvePoint], millivolts: u16) -> u8 {
    let (first, last) = (points[0], points[points.len() - 1]);
    if millivolts >= first.millivolts {
        return first.percent;
    }
    if millivolts <= last.millivolts {
        return last.percent;
    }
    let pair = points
        .windows(2)
        .find(|pair| millivolts >= pair[1].millivolts)
        .expect("a voltage between the first and the last point lies in some segment");
    let (high, low) = (pair[0], pair[1]);
    let share =
        f64::from(millivolts - low.millivolts) / f64::from(high.millivolts - low.millivolts);
    (f64::from(low.percent) + share * f64::from(high.percent - low.percent)).round() as u8
}
