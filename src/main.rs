use clap::Parser;
use itertools::Itertools;

#[derive(clap::ValueEnum, Clone, Copy)]
enum Layout {
    V,
    H,
}

#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    /// vertical or horizontal
    #[arg(short, long, value_enum, value_name = "LAYOUT", default_value_t = Layout::V)]
    layout: Layout,

    /// padding between columns, in dots
    #[arg(long = "ph", default_value_t = 0)]
    padding_h: usize,

    /// padding between rows, in dots
    #[arg(long = "pv", default_value_t = 0)]
    padding_v: usize,

    /// A-Z only for best effect, but technically any UTF-8 is allowed, lines or columns (layout-dependent) are split by whitespace
    #[arg(required = true, value_name = "TEXT")]
    text: String,
}

// #[derive(Subcommand)]
// enum Commands {
//     /// Solves the drawing for a specific Wordle answer
//     Solve {
//         #[arg(required = true)]
//         wordle_answer: String,
//     },
//     /// Checks all words for compatibility with the drawing and returns a count
//     Test,
// }

// text
// -> matrix of letters (pick layout, all vertical/horizontal: flat, words, width matrix, height matrix)
// -> column/line spacing
// -> matrix of dots
// -> string of braille

// Source - https://stackoverflow.com/a/64499219
// Posted by Netwave, modified by community. See post 'Timeline' for change history
// Retrieved 2026-12-20, License - CC BY-SA 4.0

fn transpose<T>(v: Vec<Vec<T>>) -> Vec<Vec<T>>
where
    T: Copy,
{
    assert!(!v.is_empty());
    (0..v[0].len())
        .map(|i| v.iter().map(|inner| inner[i]).collect::<Vec<T>>())
        .collect()
}

// for code clarity only, i'm not actually sure how to do this in a nicer way, but this makes intersperse work nicely
#[derive(Clone, Copy)]
enum MatrixEntry {
    Padding,
    Empty,
    Char(u8),
}

fn to_char_matrix(cli: &Cli) -> Vec<Vec<u8>> {
    // this current implementation is words-v specific

    let horizontal_words = cli.text.split_ascii_whitespace().collect_vec();

    let max_len = horizontal_words.iter().map(|s| s.len()).max().unwrap();

    match cli.layout {
        Layout::V => transpose(
            horizontal_words
                .iter()
                .map(|s| format!("{:<1$}", s, max_len))
                .map(|s| s.bytes().collect_vec())
                .rev()
                .collect_vec(),
        ),
        Layout::H => horizontal_words
            .iter()
            .map(|s| format!("{:<1$}", s, max_len))
            .map(|s| s.bytes().collect_vec())
            .collect_vec(),
    }
}

macro_rules! cm {
    ($c:expr, $mask:expr) => {
        ($c & $mask) == $mask
    };
}

fn char_to_void(c: u8) -> [[bool; 3]; 3] {
    [
        [cm!(c, 64), cm!(c, 128), cm!(c, 32)],
        [cm!(c, 16), false, cm!(c, 8)],
        [cm!(c, 4), cm!(c, 1), cm!(c, 2)],
    ]
}

fn to_bin_matrix(char_matrix: Vec<Vec<u8>>, cli: &Cli) -> Vec<Vec<bool>> {
    let with_padding = char_matrix.iter().map(|l| {
        Itertools::intersperse(
            l.iter().map(|&c| {
                if c != (' ' as u8) {
                    MatrixEntry::Char(c)
                } else {
                    MatrixEntry::Empty
                }
            }),
            MatrixEntry::Padding,
        )
    });

    let orig_width = char_matrix[0].len();
    let orig_height = char_matrix.len();

    let dots_width_prepad = orig_width * 3 + (orig_width - 1) * cli.padding_h;
    let dots_height_prepad = orig_height * 3 + (orig_height - 1) * cli.padding_v;

    let braille_width = 2;
    let braille_height = 4;

    let width_rem  = dots_width_prepad  % braille_width;
    let height_rem = dots_height_prepad % braille_height;

    let leftpad_width  = if width_rem != 0 { braille_width - (dots_width_prepad % braille_width) } else { 0 };
    let leftpad_height = if height_rem != 0 { braille_height - (dots_height_prepad % braille_height) } else { 0 };

    let dots_width = dots_width_prepad + leftpad_width;
    let dots_height = dots_height_prepad + leftpad_height;

    // println!("pre: {}, pad: {}", dots_height_prepad, leftpad_height);

    let mut dots_matrix = vec![vec![false; dots_width]; dots_height];

    let mut x = leftpad_width;
    let mut y = 0;

    for line in with_padding {
        for entry in line {
            match entry {
                MatrixEntry::Char(c) => {
                    // like in ror2!
                    let void_fields = char_to_void(c);

                    for y_off in 0..3 {
                        dots_matrix[y + y_off][x..x + 3]
                            .copy_from_slice(void_fields[y_off].as_slice());
                    }

                    x += 3;
                }
                MatrixEntry::Empty => {
                    // false is default
                    x += 3;
                }
                MatrixEntry::Padding => {
                    for y_off in 0..3 {
                        dots_matrix[y + y_off][x..x + cli.padding_h]
                            .copy_from_slice(vec![false; cli.padding_h].as_slice());
                    }

                    x += cli.padding_h;
                }
            }
        }

        x = leftpad_width;
        y += 3;

        for y_off in 0..cli.padding_v {
            dots_matrix[y + y_off].fill(false);
        }

        y += cli.padding_v;
    }

    dots_matrix
}

fn braille_char(dots: [[bool; 2]; 4]) -> char {
    const BASE: u32 = 0x2800;

    let weights: [[u32; 2]; 4] = [[0x1, 0x8], [0x2, 0x10], [0x4, 0x20], [0x40, 0x80]];

    let sum: u32 = dots
        .iter()
        .flatten()
        .zip(weights.iter().flatten())
        .map(|(&b, &w)| if b { w } else { 0 })
        .sum();

    // println!("{:x}", BASE + sum);
    char::from_u32(BASE + sum).unwrap()
}

fn to_braille_string(dots_matrix: Vec<Vec<bool>>) -> String {
    assert!(dots_matrix[0].len() % 2 == 0);
    assert!(dots_matrix.len() % 4 == 0);

    let mut out = String::new();

    let mut x = 0;
    let mut y = 0;

    while y < dots_matrix.len() {
        while x < dots_matrix[0].len() {
            let table = [
                [dots_matrix[y][x], dots_matrix[y][x + 1]],
                [dots_matrix[y + 1][x], dots_matrix[y + 1][x + 1]],
                [dots_matrix[y + 2][x], dots_matrix[y + 2][x + 1]],
                [dots_matrix[y + 3][x], dots_matrix[y + 3][x + 1]],
            ];
            out.push(braille_char(table));

            x += 2;
        }

        x = 0;
        y += 4;
        if y < dots_matrix.len() {
            out.push('\n');
        }
    }

    out
}

fn main() {
    // println!("{}", char::from_u32(0x2813).unwrap());

    let cli = Cli::parse();

    let char_matrix = to_char_matrix(&cli);

    // for line in char_matrix.iter() {
    //     println!("{}", String::from_utf8(line.clone()).unwrap());
    // };

    let dots_matrix = to_bin_matrix(char_matrix, &cli);

    // for line in &dots_matrix {
    //     for c in line {
    //         if *c {
    //             print!(".");
    //         } else {
    //             print!(" ");
    //         }
    //     }
    //     println!();
    // }

    // println!("{}x{}", dots_matrix[0].len(), dots_matrix.len());

    let braille = to_braille_string(dots_matrix);

    print!("{braille}");
}

/* args :: Parser Args
args = Args
    <$> argument str
        (  metavar "TEXT"
        <> help "Text to be converted" )
    <*> option auto
        ( long "layout"
        <> short 'l'
        <> value (Layout 0 0)
        )

opts :: ParserInfo Args
opts = info (args <**> helper)
    ( fullDesc
    <> progDesc "Print a string encoded as void cipher using unicode braille characters")

voidChar :: Char -> [Bool]
voidChar c = map (\mask -> case mask of
        0 -> False
        _ ->(num .&. mask) == mask)
        [ 64, 128,  32,
          16,   0,   8,
           4,   1,   2]
    where num = ord c

mkCharColumns :: String -> Layout -> [[Bool]] -- [1st Column, 2nd Column, ...], columns are filled with chunks of 8 bools
mkCharColumns text layout = concat <$> [voidChar <$> text]
-- 1xn for now
-- might replace layout with just columns */
