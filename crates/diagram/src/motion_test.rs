use super::*;
use vizshape::style::Rgb;

#[test]
fn flows_convert_to_cells_with_at_least_one_cell_dashes() {
    let ant = Flow {
        dash: [10.0, 10.0],
        speed: 40.0,
    };
    assert_eq!(
        flow_cells(ant, 8.0),
        Flow {
            dash: [1.0, 1.0],
            speed: 5.0
        }
    );
    assert_eq!(
        flow_cells(ant, 4.0),
        Flow {
            dash: [3.0, 3.0],
            speed: 10.0
        }
    );
    // 反向保留符号，极短的虚线段仍是 1 格。
    let back = flow_cells(
        Flow {
            dash: [1.0, 30.0],
            speed: -16.0,
        },
        16.0,
    );
    assert_eq!(back.dash, [1.0, 2.0]);
    assert_eq!(back.speed, -1.0);
}

#[test]
fn bad_scales_fall_back_to_the_mermaid_cell_width() {
    let f = Flow {
        dash: [9.0, 5.0],
        speed: 45.0,
    };
    assert_eq!(flow_cells(f, 0.0), flow_cells(f, MERMAID_PX_PER_COL));
    assert_eq!(flow_cells(f, f64::NAN), flow_cells(f, MERMAID_PX_PER_COL));
}

#[test]
fn pulses_convert_lengths_and_keep_period_rings_and_color() {
    let red = Some(Rgb(255, 0, 0));
    assert_eq!(
        pulse_cells(
            Pulse::Breathe {
                period: 1000.0,
                width: 20.0,
                color: red
            },
            8.0
        ),
        Pulse::Breathe {
            period: 1000.0,
            width: 2.5,
            color: red
        }
    );
    assert_eq!(
        pulse_cells(
            Pulse::Ripple {
                period: 5000.0,
                rings: 5,
                spread: 4.0,
                color: None
            },
            8.0
        ),
        Pulse::Ripple {
            period: 5000.0,
            rings: 5,
            spread: 1.0,
            color: None
        }
    );
}
