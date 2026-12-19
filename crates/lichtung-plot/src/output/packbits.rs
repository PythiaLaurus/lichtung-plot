//! Apple/Adobe PackBits byte-level run-length encoding shared by PSD and PICT.

pub(crate) fn encode_rle(input: &[u8], out: &mut Vec<u8>) {
    let n = input.len();
    let mut i = 0;
    while i < n {
        let mut run = 1usize;
        while i + run < n && run < 128 && input[i + run] == input[i] {
            run += 1;
        }
        if run >= 3 {
            out.push(u8::try_from(257 - run).expect("run length is 3..=128"));
            out.push(input[i]);
            i += run;
        } else {
            let lit_start = i;
            while i < n && (i - lit_start) < 128 {
                let mut next_run = 1usize;
                while i + next_run < n && next_run < 3 && input[i + next_run] == input[i] {
                    next_run += 1;
                }
                if next_run >= 3 {
                    break;
                }
                i += 1;
            }
            let count = i - lit_start;
            out.push(u8::try_from(count - 1).expect("literal count is 1..=128"));
            out.extend_from_slice(&input[lit_start..i]);
        }
    }
}
