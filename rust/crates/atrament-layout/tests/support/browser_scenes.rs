//! Chromium layout oracle scenes (extracted from the legacy `browserScenes_data()` table).

use super::BrowserScene;

#[derive(Debug)]
struct Row {
    name: &'static str,
    width: f32,
    height: f32,
    scene: &'static str,
    rects: &'static [f32],
}

const ROWS: &[Row] = &[
    Row {
        name: "flex-basis 0 texts, auto row",
        width: 800.0,
        height: 600.0,
        scene: "(| [40 40 40|flex-grow:1;flex-basis:0px] [60 60|flex-grow:1;flex-basis:0px])",
        rects: &[
            0.0, 0.0, 270.0, 40.0, 0.0, 0.0, 135.0, 40.0, 135.0, 0.0, 135.0, 40.0,
        ],
    },
    Row {
        name: "flex-basis 0 texts, narrow window",
        width: 150.0,
        height: 600.0,
        scene: "(| [40 40 40|flex-grow:1;flex-basis:0px] [60 60|flex-grow:1;flex-basis:0px])",
        rects: &[
            0.0, 0.0, 150.0, 60.0, 0.0, 0.0, 75.0, 60.0, 75.0, 0.0, 75.0, 60.0,
        ],
    },
    Row {
        name: "text basis 0 beside basis auto",
        width: 800.0,
        height: 600.0,
        scene: "(width:400px| [100 100 100|flex-grow:1;flex-basis:0px] [100 100|flex-grow:1])",
        rects: &[
            0.0, 0.0, 400.0, 60.0, 0.0, 0.0, 100.0, 60.0, 100.0, 0.0, 300.0, 60.0,
        ],
    },
    Row {
        name: "wrapping row, fit-content",
        width: 250.0,
        height: 600.0,
        scene: "(flex-wrap:wrap;column-gap:10px| (width:100px;height:20px) (width:100px;height:20px) (width:100px;height:20px))",
        rects: &[
            0.0, 0.0, 250.0, 40.0, 0.0, 0.0, 100.0, 20.0, 110.0, 0.0, 100.0, 20.0, 0.0, 20.0,
            100.0, 20.0,
        ],
    },
    Row {
        name: "list of rows with growing text",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:320px;padding:12px;row-gap:6px| (column-gap:8px;align-items:center| (width:20px;height:20px;flex-shrink:0) [50 30 70 40 60 50|flex-grow:1] (width:12px;height:12px;flex-shrink:0)) (column-gap:8px| [80 80 80|flex-grow:1] [30|]))",
        rects: &[
            0.0, 0.0, 320.0, 110.0, 12.0, 12.0, 296.0, 40.0, 0.0, 10.0, 20.0, 20.0, 28.0, 0.0,
            248.0, 40.0, 284.0, 14.0, 12.0, 12.0, 12.0, 58.0, 296.0, 40.0, 0.0, 0.0, 258.0, 40.0,
            266.0, 0.0, 30.0, 40.0,
        ],
    },
    Row {
        name: "column, flex-start texts",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:300px;align-items:flex-start| [50 50 50 50 50 50 50 50|] [30 30|])",
        rects: &[
            0.0, 0.0, 300.0, 60.0, 0.0, 0.0, 300.0, 40.0, 0.0, 40.0, 70.0, 20.0,
        ],
    },
    Row {
        name: "column, centred texts",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:300px;align-items:center| [50 50|] [50 50 50 50 50 50|])",
        rects: &[
            0.0, 0.0, 300.0, 60.0, 95.0, 0.0, 110.0, 20.0, 0.0, 20.0, 300.0, 40.0,
        ],
    },
    Row {
        name: "grow with max and min",
        width: 800.0,
        height: 600.0,
        scene: "(width:500px| (flex-grow:1;max-width:100px;height:10px) (flex-grow:1;height:10px) (flex-grow:2;min-width:250px;height:10px))",
        rects: &[
            0.0, 0.0, 500.0, 10.0, 0.0, 0.0, 100.0, 10.0, 100.0, 0.0, 133.328, 10.0, 233.328, 0.0,
            266.672, 10.0,
        ],
    },
    Row {
        name: "wrap, each line grows",
        width: 800.0,
        height: 600.0,
        scene: "(flex-wrap:wrap;width:300px;row-gap:4px| (flex-grow:1;flex-basis:120px;height:10px) (flex-grow:1;flex-basis:120px;height:10px) (flex-grow:1;flex-basis:120px;height:10px) (flex-grow:3;flex-basis:50px;height:10px))",
        rects: &[
            0.0, 0.0, 300.0, 24.0, 0.0, 0.0, 150.0, 10.0, 150.0, 0.0, 150.0, 10.0, 0.0, 14.0,
            152.5, 10.0, 152.5, 14.0, 147.5, 10.0,
        ],
    },
    Row {
        name: "sidebar and content",
        width: 800.0,
        height: 600.0,
        scene: "(width:100%;height:100%| (flex-direction:column;width:200px;flex-shrink:0;padding:8px;row-gap:4px| [60 40|] [70 50 30|] [40|]) (flex-direction:column;flex-grow:1;min-width:0| (height:40px;flex-shrink:0;padding:0px 10px;align-items:center| [80 60|flex-grow:1] (width:24px;height:24px)) (flex-direction:column;flex-grow:1;overflow:hidden;padding:10px;row-gap:10px| [50 50 50 50 50 50 50 50 50 50 50 50 50 50 50 50 50 50 50 50|] [40 40 40|])))",
        rects: &[
            0.0, 0.0, 800.0, 600.0, 0.0, 0.0, 200.0, 600.0, 8.0, 8.0, 184.0, 20.0, 8.0, 32.0,
            184.0, 20.0, 8.0, 56.0, 184.0, 20.0, 200.0, 0.0, 600.0, 600.0, 0.0, 0.0, 600.0, 40.0,
            10.0, 10.0, 556.0, 20.0, 566.0, 8.0, 24.0, 24.0, 0.0, 40.0, 600.0, 560.0, 10.0, 10.0,
            580.0, 60.0, 10.0, 80.0, 580.0, 20.0,
        ],
    },
    Row {
        name: "nested row keeps its longest word",
        width: 800.0,
        height: 600.0,
        scene: "(width:200px| (flex-grow:1| [300|]) (width:50px;height:10px))",
        rects: &[
            0.0, 0.0, 200.0, 20.0, 0.0, 0.0, 300.0, 20.0, 0.0, 0.0, 300.0, 20.0, 300.0, 0.0, 0.0,
            10.0,
        ],
    },
    Row {
        name: "nested row with min-width 0",
        width: 800.0,
        height: 600.0,
        scene: "(width:200px| (flex-grow:1;min-width:0px| [300|]) (width:50px;height:10px))",
        rects: &[
            0.0, 0.0, 200.0, 20.0, 0.0, 0.0, 171.422, 20.0, 0.0, 0.0, 300.0, 20.0, 171.422, 0.0,
            28.578, 10.0,
        ],
    },
    Row {
        name: "column, percentage basis of auto height",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:200px| (flex-basis:50%| [50 50 50 50|]) (height:30px))",
        rects: &[
            0.0, 0.0, 200.0, 70.0, 0.0, 0.0, 200.0, 40.0, 0.0, 0.0, 200.0, 40.0, 0.0, 40.0, 200.0,
            30.0,
        ],
    },
    Row {
        name: "column shrinks to a min-height",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:100px;height:100px| (height:80px;min-height:60px) (height:80px))",
        rects: &[
            0.0, 0.0, 100.0, 100.0, 0.0, 0.0, 100.0, 60.0, 0.0, 60.0, 100.0, 40.0,
        ],
    },
    Row {
        name: "margins in wrapped lines",
        width: 800.0,
        height: 600.0,
        scene: "(flex-wrap:wrap;width:220px| (width:100px;height:20px;margin:5px) (width:100px;height:30px;margin:5px 10px) (width:100px;height:10px;margin:0px 0px 0px auto))",
        rects: &[
            0.0, 0.0, 220.0, 70.0, 5.0, 5.0, 100.0, 20.0, 10.0, 35.0, 100.0, 30.0, 120.0, 30.0,
            100.0, 10.0,
        ],
    },
    Row {
        name: "column auto margins",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:100px;height:200px| (height:30px;margin-top:auto) (height:30px) (height:30px;margin-bottom:auto) (height:30px))",
        rects: &[
            0.0, 0.0, 100.0, 200.0, 0.0, 40.0, 100.0, 30.0, 0.0, 70.0, 100.0, 30.0, 0.0, 100.0,
            100.0, 30.0, 0.0, 170.0, 100.0, 30.0,
        ],
    },
    Row {
        name: "absolute in column-reverse",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column-reverse;width:200px;height:200px;padding:10px;align-items:center| (height:50px;width:50px) (position:absolute;width:40px;height:40px))",
        rects: &[
            0.0, 0.0, 200.0, 200.0, 75.0, 140.0, 50.0, 50.0, 80.0, 150.0, 40.0, 40.0,
        ],
    },
    Row {
        name: "column space-between, auto height",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;justify-content:space-between;width:100px| (height:20px) (height:30px))",
        rects: &[
            0.0, 0.0, 100.0, 50.0, 0.0, 0.0, 100.0, 20.0, 0.0, 20.0, 100.0, 30.0,
        ],
    },
    Row {
        name: "row-reverse wrap with gaps",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:row-reverse;flex-wrap:wrap;width:250px;column-gap:10px;row-gap:5px| (width:100px;height:20px) (width:100px;height:20px) (width:100px;height:20px))",
        rects: &[
            0.0, 0.0, 250.0, 45.0, 150.0, 0.0, 100.0, 20.0, 40.0, 0.0, 100.0, 20.0, 150.0, 25.0,
            100.0, 20.0,
        ],
    },
    Row {
        name: "absolute text, static centre",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;height:100px;justify-content:center| [60 60 60 60 60|position:absolute;top:10px])",
        rects: &[0.0, 0.0, 300.0, 100.0, 0.0, 10.0, 300.0, 40.0],
    },
    Row {
        name: "scrolled column beside a growing item",
        width: 800.0,
        height: 600.0,
        scene: "(width:400px;height:300px| (flex-direction:column;width:150px;overflow:auto| (height:500px;flex-shrink:0)) (flex-grow:1))",
        rects: &[
            0.0, 0.0, 400.0, 300.0, 0.0, 0.0, 150.0, 300.0, 0.0, 0.0, 150.0, 500.0, 150.0, 0.0,
            250.0, 300.0,
        ],
    },
    Row {
        name: "stretched lines with min and max",
        width: 800.0,
        height: 600.0,
        scene: "(flex-wrap:wrap;width:200px;height:100px| (width:120px;max-height:30px) (width:120px;min-height:70px))",
        rects: &[
            0.0, 0.0, 200.0, 100.0, 0.0, 0.0, 120.0, 15.0, 0.0, 15.0, 120.0, 85.0,
        ],
    },
    Row {
        name: "column of texts that shrink",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:100px;height:100px| [40 40 40 40 40 40|overflow:hidden] [40 40 40 40 40 40|overflow:hidden])",
        rects: &[
            0.0, 0.0, 100.0, 100.0, 0.0, 0.0, 100.0, 50.0, 0.0, 50.0, 100.0, 50.0,
        ],
    },
    Row {
        name: "card grid",
        width: 800.0,
        height: 600.0,
        scene: "(flex-wrap:wrap;width:520px;padding:10px;column-gap:10px;row-gap:10px;align-content:flex-start| (flex-direction:column;width:160px;padding:8px;border-width:1px| (height:90px) [70 50 80|margin-top:6px] [40 30|]) (flex-direction:column;width:160px;padding:8px;border-width:1px| (height:90px) [70|margin-top:6px]) (flex-direction:column;width:160px;padding:8px;border-width:1px| (height:90px) [70 50 80 60 40 30|margin-top:6px]) (flex-direction:column;width:160px;padding:8px;border-width:1px| (height:90px)))",
        rects: &[
            0.0, 0.0, 520.0, 332.0, 10.0, 10.0, 160.0, 194.0, 9.0, 9.0, 142.0, 90.0, 9.0, 105.0,
            142.0, 40.0, 9.0, 145.0, 142.0, 20.0, 180.0, 10.0, 160.0, 194.0, 9.0, 9.0, 142.0, 90.0,
            9.0, 105.0, 142.0, 20.0, 350.0, 10.0, 160.0, 194.0, 9.0, 9.0, 142.0, 90.0, 9.0, 105.0,
            142.0, 80.0, 10.0, 214.0, 160.0, 108.0, 9.0, 9.0, 142.0, 90.0,
        ],
    },
    Row {
        name: "toolbar with spacer",
        width: 800.0,
        height: 600.0,
        scene: "(width:500px;height:40px;align-items:center;padding:0px 8px;column-gap:4px| (width:32px;height:32px) [60 40|] (flex-grow:1) (width:32px;height:32px) (width:32px;height:32px;margin-left:12px))",
        rects: &[
            0.0, 0.0, 500.0, 40.0, 8.0, 4.0, 32.0, 32.0, 44.0, 10.0, 110.0, 20.0, 158.0, 20.0,
            250.0, 0.0, 412.0, 4.0, 32.0, 32.0, 460.0, 4.0, 32.0, 32.0,
        ],
    },
    Row {
        name: "row in fit-content column",
        width: 400.0,
        height: 600.0,
        scene: "(flex-direction:column;align-items:flex-start;padding:4px| (column-gap:6px| [30 30 30 30 30 30 30 30|] (width:16px;height:16px;flex-shrink:0)) (width:50px;height:10px))",
        rects: &[
            0.0, 0.0, 340.0, 38.0, 4.0, 4.0, 332.0, 20.0, 0.0, 0.0, 310.0, 20.0, 316.0, 0.0, 16.0,
            16.0, 4.0, 24.0, 50.0, 10.0,
        ],
    },
    Row {
        name: "column grow in definite height",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:200px;height:400px| (height:50px) (flex-grow:1;flex-direction:column| [40 40 40 40 40|]) (flex-grow:2) (height:30px;flex-shrink:0))",
        rects: &[
            0.0, 0.0, 200.0, 400.0, 0.0, 0.0, 200.0, 50.0, 0.0, 50.0, 200.0, 133.328, 0.0, 0.0,
            200.0, 40.0, 0.0, 183.328, 200.0, 186.672, 0.0, 370.0, 200.0, 30.0,
        ],
    },
    Row {
        name: "nested wrapping text column in row",
        width: 800.0,
        height: 600.0,
        scene: "(width:500px;column-gap:10px;align-items:flex-start| (flex-direction:column;flex-grow:1;flex-basis:0px| [50 50 50 50 50 50 50 50|] [20|]) (flex-direction:column;flex-grow:2;flex-basis:0px| [90 90 90 90 90|]))",
        rects: &[
            0.0, 0.0, 500.0, 100.0, 0.0, 0.0, 163.328, 100.0, 0.0, 0.0, 163.328, 80.0, 0.0, 80.0,
            163.328, 20.0, 173.328, 0.0, 326.672, 40.0, 0.0, 0.0, 326.672, 40.0,
        ],
    },
    Row {
        name: "max-width centred column",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:100%;align-items:center;padding:20px| (flex-direction:column;width:100%;max-width:300px;row-gap:8px| [80 80 80 80 80|] (height:40px)))",
        rects: &[
            0.0, 0.0, 800.0, 128.0, 250.0, 20.0, 300.0, 88.0, 0.0, 0.0, 300.0, 40.0, 0.0, 48.0,
            300.0, 40.0,
        ],
    },
    Row {
        name: "percentage of a stretched column",
        width: 800.0,
        height: 600.0,
        scene: "(height:200px| (flex-direction:column;width:100px| (height:50%;width:50%)))",
        rects: &[
            0.0, 0.0, 100.0, 200.0, 0.0, 0.0, 100.0, 200.0, 0.0, 0.0, 50.0, 100.0,
        ],
    },
    Row {
        name: "aspect ratio under a min-width",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;height:50px;align-items:flex-start| (aspect-ratio:2;width:20px;min-width:40px) (aspect-ratio:2;height:10px;max-height:6px))",
        rects: &[
            0.0, 0.0, 300.0, 50.0, 0.0, 0.0, 40.0, 20.0, 40.0, 0.0, 12.0, 6.0,
        ],
    },
    Row {
        name: "column wrap with align-content and gaps",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;flex-wrap:wrap;height:100px;width:200px;align-content:space-between;row-gap:10px;column-gap:5px| (width:40px;height:40px) (width:50px;height:40px) (width:40px;height:40px) (width:30px;height:20px))",
        rects: &[
            0.0, 0.0, 200.0, 100.0, 0.0, 0.0, 40.0, 40.0, 0.0, 50.0, 50.0, 40.0, 160.0, 0.0, 40.0,
            40.0, 160.0, 50.0, 30.0, 20.0,
        ],
    },
    Row {
        name: "auto margin in a wrapped line",
        width: 800.0,
        height: 600.0,
        scene: "(flex-wrap:wrap;width:250px;justify-content:center| (width:100px;height:10px) (width:100px;height:10px) (width:100px;height:10px;margin-left:auto))",
        rects: &[
            0.0, 0.0, 250.0, 20.0, 25.0, 0.0, 100.0, 10.0, 125.0, 0.0, 100.0, 10.0, 150.0, 10.0,
            100.0, 10.0,
        ],
    },
    Row {
        name: "absolute text with right inset",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;height:100px;padding:5px| [40 40 40 40 40 40 40 40|position:absolute;right:10px;bottom:0px])",
        rects: &[0.0, 0.0, 300.0, 100.0, 0.0, 60.0, 290.0, 40.0],
    },
    Row {
        name: "absolute text with left inset",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;height:100px| [40 40 40 40 40 40 40 40|position:absolute;left:150px])",
        rects: &[0.0, 0.0, 300.0, 100.0, 150.0, 0.0, 150.0, 60.0],
    },
    Row {
        name: "percentage basis in an auto row",
        width: 800.0,
        height: 600.0,
        scene: "(| [40 40|flex-grow:1;flex-basis:0%] [60|flex-grow:1;flex-basis:0%])",
        rects: &[
            0.0, 0.0, 150.0, 40.0, 0.0, 0.0, 75.0, 40.0, 75.0, 0.0, 75.0, 40.0,
        ],
    },
    Row {
        name: "stretch with max-width in a column",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:300px| [50 50 50 50 50 50|max-width:120px] (height:10px;max-width:50%) (height:10px;width:80%;align-self:center))",
        rects: &[
            0.0, 0.0, 300.0, 80.0, 0.0, 0.0, 120.0, 60.0, 0.0, 60.0, 150.0, 10.0, 30.0, 70.0,
            240.0, 10.0,
        ],
    },
    Row {
        name: "padded bordered text shrinks",
        width: 800.0,
        height: 600.0,
        scene: "(width:150px| [40 40 40 40|padding:5px;border-width:2px] (width:60px;height:10px))",
        rects: &[
            0.0, 0.0, 150.0, 54.0, 0.0, 0.0, 117.359, 54.0, 117.359, 0.0, 32.641, 10.0,
        ],
    },
    Row {
        name: "column cannot shrink below wrapped rows",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:200px;height:50px| (| [50 50 50 50 50 50|]) (height:40px))",
        rects: &[
            0.0, 0.0, 200.0, 50.0, 0.0, 0.0, 200.0, 40.0, 0.0, 0.0, 200.0, 40.0, 0.0, 40.0, 200.0,
            10.0,
        ],
    },
    Row {
        name: "auto column with growing items",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:100px| (height:20px;flex-grow:1) (height:30px;flex-grow:2))",
        rects: &[
            0.0, 0.0, 100.0, 50.0, 0.0, 0.0, 100.0, 20.0, 0.0, 20.0, 100.0, 30.0,
        ],
    },
    Row {
        name: "min-height above the row height",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;height:50px| (width:50px;min-height:80px) (width:50px))",
        rects: &[
            0.0, 0.0, 300.0, 50.0, 0.0, 0.0, 50.0, 80.0, 50.0, 0.0, 50.0, 50.0,
        ],
    },
    Row {
        name: "negative margins",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;height:100px| (width:100px;height:50px;margin:-10px -20px 0px 0px) (width:100px;height:50px;margin-left:-30px) (width:100px;height:50px;margin-top:-5px))",
        rects: &[
            0.0, 0.0, 300.0, 100.0, 0.0, -10.0, 100.0, 50.0, 50.0, 0.0, 100.0, 50.0, 150.0, -5.0,
            100.0, 50.0,
        ],
    },
    Row {
        name: "column-reverse with auto margins",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column-reverse;width:100px;height:200px| (height:30px;margin-bottom:auto) (height:40px))",
        rects: &[
            0.0, 0.0, 100.0, 200.0, 0.0, 40.0, 100.0, 30.0, 0.0, 0.0, 100.0, 40.0,
        ],
    },
    Row {
        name: "centred overflow in a column",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:100px;height:100px;justify-content:center| (height:80px;flex-shrink:0) (height:60px;flex-shrink:0))",
        rects: &[
            0.0, 0.0, 100.0, 100.0, 0.0, -20.0, 100.0, 80.0, 0.0, 60.0, 100.0, 60.0,
        ],
    },
    Row {
        name: "wrapped lines centred",
        width: 800.0,
        height: 600.0,
        scene: "(flex-wrap:wrap;width:200px;align-items:center| (width:90px;height:20px) (width:90px;height:50px) (width:90px;height:30px) (width:90px;height:10px))",
        rects: &[
            0.0, 0.0, 200.0, 80.0, 0.0, 15.0, 90.0, 20.0, 90.0, 0.0, 90.0, 50.0, 0.0, 50.0, 90.0,
            30.0, 90.0, 60.0, 90.0, 10.0,
        ],
    },
    Row {
        name: "gaps and space-between",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;column-gap:20px;justify-content:space-between| (width:50px;height:10px) (width:50px;height:10px) (width:50px;height:10px))",
        rects: &[
            0.0, 0.0, 300.0, 10.0, 0.0, 0.0, 50.0, 10.0, 125.0, 0.0, 50.0, 10.0, 250.0, 0.0, 50.0,
            10.0,
        ],
    },
    Row {
        name: "percentage min, max and margins",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:400px;height:300px| (min-height:20%;width:10%) (max-width:50%;height:10px;margin:5% 10%) (height:10%;flex-shrink:0))",
        rects: &[
            0.0, 0.0, 400.0, 300.0, 0.0, 0.0, 40.0, 60.0, 40.0, 80.0, 200.0, 10.0, 0.0, 110.0,
            400.0, 30.0,
        ],
    },
    Row {
        name: "row with a max-height stretches less",
        width: 800.0,
        height: 600.0,
        scene: "(width:300px;max-height:40px| (width:50px;height:100px) (width:50px))",
        rects: &[
            0.0, 0.0, 300.0, 40.0, 0.0, 0.0, 50.0, 100.0, 50.0, 0.0, 50.0, 40.0,
        ],
    },
    Row {
        name: "flex base above the max",
        width: 800.0,
        height: 600.0,
        scene: "(width:400px| (flex-basis:300px;max-width:100px;flex-grow:1;height:10px) (flex-basis:100px;flex-grow:1;height:10px))",
        rects: &[
            0.0, 0.0, 400.0, 10.0, 0.0, 0.0, 100.0, 10.0, 100.0, 0.0, 300.0, 10.0,
        ],
    },
    Row {
        name: "text stretched up to a max-width",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:400px| [60 60 60 60 60 60|max-width:200px;padding:0px 10px])",
        rects: &[0.0, 0.0, 400.0, 60.0, 0.0, 0.0, 200.0, 60.0],
    },
    Row {
        name: "deep auto layout",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;padding:10px;row-gap:5px| (column-gap:5px| (flex-direction:column| [30 30|] [50|]) (flex-direction:column;justify-content:flex-end| (width:20px;height:5px))) (padding:3px;border-width:1px| [100 100 100|]))",
        rects: &[
            0.0, 0.0, 348.0, 93.0, 10.0, 10.0, 328.0, 40.0, 0.0, 0.0, 70.0, 40.0, 0.0, 0.0, 70.0,
            20.0, 0.0, 20.0, 70.0, 20.0, 75.0, 0.0, 20.0, 40.0, 0.0, 35.0, 20.0, 5.0, 10.0, 55.0,
            328.0, 28.0, 4.0, 4.0, 320.0, 20.0,
        ],
    },
    Row {
        name: "auto root column, percentage width",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column| [40 40 40|] (width:50%;height:10px))",
        rects: &[
            0.0, 0.0, 140.0, 30.0, 0.0, 0.0, 140.0, 20.0, 0.0, 20.0, 70.0, 10.0,
        ],
    },
    Row {
        name: "auto root row, percentage margin",
        width: 800.0,
        height: 600.0,
        scene: "(| (width:100px;height:10px) (width:20px;height:10px;margin-left:10%))",
        rects: &[
            0.0, 0.0, 120.0, 10.0, 0.0, 0.0, 90.0, 10.0, 102.0, 0.0, 18.0, 10.0,
        ],
    },
    Row {
        name: "outline blocks",
        width: 800.0,
        height: 600.0,
        scene: "(flex-direction:column;width:300px;row-gap:2px| (column-gap:6px| (width:6px;height:6px;margin-top:7px;flex-shrink:0) [60 40 70 50 30 80 40|]) (column-gap:6px;padding-left:20px| (width:6px;height:6px;margin-top:7px;flex-shrink:0) [30|]))",
        rects: &[
            0.0, 0.0, 300.0, 62.0, 0.0, 0.0, 300.0, 40.0, 0.0, 7.0, 6.0, 6.0, 12.0, 0.0, 288.0,
            40.0, 0.0, 42.0, 300.0, 20.0, 20.0, 7.0, 6.0, 6.0, 32.0, 0.0, 30.0, 20.0,
        ],
    },
];

/// Every Chromium browser scene row.
pub fn browser_scenes() -> Vec<BrowserScene> {
    ROWS.iter()
        .map(|row| BrowserScene {
            name: row.name.to_string(),
            width: row.width,
            height: row.height,
            scene: row.scene.to_string(),
            rects: row.rects.to_vec(),
        })
        .collect()
}
