//! JavaScript's Array.prototype.sort as V8 runs it (TimSort: runs found and made, binary insertion under the minimum
//! run, merges with galloping), so a comparator that is not a strict order - the engine's "same row within half a
//! letter" comparators - puts things in the very order the JS engine does. A comparator's NaN counts as 0.

struct St<'c, F: FnMut(usize, usize) -> f64> {
    cmp: &'c mut F,
    min_gallop: usize,
    runs: Vec<(usize, usize)>,
}

impl<F: FnMut(usize, usize) -> f64> St<'_, F> {
    fn c(&mut self, x: usize, y: usize) -> f64 {
        let v = (self.cmp)(x, y);
        if v.is_nan() { 0.0 } else { v }
    }
}

fn min_run(mut n: usize) -> usize {
    let mut r = 0;
    while n >= 64 {
        r |= n & 1;
        n >>= 1;
    }
    n + r
}

fn binary_insertion<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, a: &mut [usize], low: usize, start0: usize, high: usize) {
    let mut start = if low == start0 { start0 + 1 } else { start0 };
    while start < high {
        let pivot = a[start];
        let (mut left, mut right) = (low, start);
        while left < right {
            let mid = left + ((right - left) >> 1);
            if s.c(pivot, a[mid]) < 0.0 {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        let mut p = start;
        while p > left {
            a[p] = a[p - 1];
            p -= 1;
        }
        a[left] = pivot;
        start += 1;
    }
}

fn count_and_make_run<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, a: &mut [usize], low_arg: usize, high: usize) -> usize {
    let low = low_arg + 1;
    if low == high {
        return 1;
    }
    let mut run = 2;
    let el_low = a[low];
    let el_pre = a[low - 1];
    let desc = s.c(el_low, el_pre) < 0.0;
    let mut prev = el_low;
    let mut idx = low + 1;
    while idx < high {
        let cur = a[idx];
        let order = s.c(cur, prev);
        if desc {
            if order >= 0.0 {
                break;
            }
        } else if order < 0.0 {
            break;
        }
        prev = cur;
        run += 1;
        idx += 1;
    }
    if desc {
        a[low_arg..low_arg + run].reverse();
    }
    run
}

/// k such that arr[base + k - 1] < key <= arr[base + k].
fn gallop_left<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, arr: &[usize], key: usize, base: usize, len: usize, hint: usize) -> usize {
    let (base, len, hint) = (base as i64, len as i64, hint as i64);
    let at = |k: i64| arr[(base + k) as usize];
    let (mut last, mut off) = (0i64, 1i64);
    if s.c(at(hint), key) < 0.0 {
        let max = len - hint;
        while off < max {
            if s.c(at(hint + off), key) >= 0.0 {
                break;
            }
            last = off;
            off = (off << 1) + 1;
        }
        off = off.min(max);
        last += hint;
        off += hint;
    } else {
        let max = hint + 1;
        while off < max {
            if s.c(at(hint - off), key) < 0.0 {
                break;
            }
            last = off;
            off = (off << 1) + 1;
        }
        off = off.min(max);
        let tmp = last;
        last = hint - off;
        off = hint - tmp;
    }
    last += 1;
    while last < off {
        let m = last + ((off - last) >> 1);
        if s.c(at(m), key) < 0.0 {
            last = m + 1;
        } else {
            off = m;
        }
    }
    off as usize
}

/// k such that arr[base + k - 1] <= key < arr[base + k].
fn gallop_right<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, arr: &[usize], key: usize, base: usize, len: usize, hint: usize) -> usize {
    let (base, len, hint) = (base as i64, len as i64, hint as i64);
    let at = |k: i64| arr[(base + k) as usize];
    let (mut last, mut off) = (0i64, 1i64);
    if s.c(key, at(hint)) < 0.0 {
        let max = hint + 1;
        while off < max {
            if s.c(key, at(hint - off)) >= 0.0 {
                break;
            }
            last = off;
            off = (off << 1) + 1;
        }
        off = off.min(max);
        let tmp = last;
        last = hint - off;
        off = hint - tmp;
    } else {
        let max = len - hint;
        while off < max {
            if s.c(key, at(hint + off)) < 0.0 {
                break;
            }
            last = off;
            off = (off << 1) + 1;
        }
        off = off.min(max);
        last += hint;
        off += hint;
    }
    last += 1;
    while last < off {
        let m = last + ((off - last) >> 1);
        if s.c(key, at(m)) < 0.0 {
            off = m;
        } else {
            last = m + 1;
        }
    }
    off as usize
}

const MIN_GALLOP_WINS: usize = 7;

fn merge_low<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, a: &mut [usize], base_a: usize, mut len_a: usize, base_b: usize, mut len_b: usize) {
    let tmp: Vec<usize> = a[base_a..base_a + len_a].to_vec();
    let mut dest = base_a;
    let mut ct = 0usize;
    let mut cb = base_b;
    a[dest] = a[cb];
    dest += 1;
    cb += 1;
    enum End {
        Succeed,
        CopyB,
    }
    let end = 'outer: {
        len_b -= 1;
        if len_b == 0 {
            break 'outer End::Succeed;
        }
        if len_a == 1 {
            break 'outer End::CopyB;
        }
        let mut min_gallop = s.min_gallop;
        loop {
            let (mut wa, mut wb) = (0usize, 0usize);
            loop {
                if s.c(a[cb], tmp[ct]) < 0.0 {
                    a[dest] = a[cb];
                    dest += 1;
                    cb += 1;
                    wb += 1;
                    len_b -= 1;
                    wa = 0;
                    if len_b == 0 {
                        break 'outer End::Succeed;
                    }
                    if wb >= min_gallop {
                        break;
                    }
                } else {
                    a[dest] = tmp[ct];
                    dest += 1;
                    ct += 1;
                    wa += 1;
                    len_a -= 1;
                    wb = 0;
                    if len_a == 1 {
                        break 'outer End::CopyB;
                    }
                    if wa >= min_gallop {
                        break;
                    }
                }
            }
            min_gallop += 1;
            let mut first = true;
            while wa >= MIN_GALLOP_WINS || wb >= MIN_GALLOP_WINS || first {
                first = false;
                min_gallop = (min_gallop - 1).max(1);
                s.min_gallop = min_gallop;
                wa = gallop_right(s, &tmp, a[cb], ct, len_a, 0);
                if wa > 0 {
                    a[dest..dest + wa].copy_from_slice(&tmp[ct..ct + wa]);
                    dest += wa;
                    ct += wa;
                    len_a -= wa;
                    if len_a == 1 {
                        break 'outer End::CopyB;
                    }
                    if len_a == 0 {
                        break 'outer End::Succeed;
                    }
                }
                a[dest] = a[cb];
                dest += 1;
                cb += 1;
                len_b -= 1;
                if len_b == 0 {
                    break 'outer End::Succeed;
                }
                let key = tmp[ct];
                wb = gallop_left(s, a, key, cb, len_b, 0);
                if wb > 0 {
                    a.copy_within(cb..cb + wb, dest);
                    dest += wb;
                    cb += wb;
                    len_b -= wb;
                    if len_b == 0 {
                        break 'outer End::Succeed;
                    }
                }
                a[dest] = tmp[ct];
                dest += 1;
                ct += 1;
                len_a -= 1;
                if len_a == 1 {
                    break 'outer End::CopyB;
                }
            }
            min_gallop += 1;
            s.min_gallop = min_gallop;
        }
    };
    match end {
        End::Succeed => {
            if len_a > 0 {
                a[dest..dest + len_a].copy_from_slice(&tmp[ct..ct + len_a]);
            }
        }
        End::CopyB => {
            a.copy_within(cb..cb + len_b, dest);
            a[dest + len_b] = tmp[ct];
        }
    }
}

fn merge_high<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, a: &mut [usize], base_a: usize, mut len_a: usize, base_b: usize, mut len_b: usize) {
    let tmp: Vec<usize> = a[base_b..base_b + len_b].to_vec();
    // (signed cursors: they step past their starts)
    let mut dest = (base_b + len_b - 1) as isize;
    let mut ct = len_b as isize - 1;
    let mut ca = (base_a + len_a - 1) as isize;
    a[dest as usize] = a[ca as usize];
    dest -= 1;
    ca -= 1;
    enum End {
        Succeed,
        CopyA,
    }
    let end = 'outer: {
        len_a -= 1;
        if len_a == 0 {
            break 'outer End::Succeed;
        }
        if len_b == 1 {
            break 'outer End::CopyA;
        }
        let mut min_gallop = s.min_gallop;
        loop {
            let (mut wa, mut wb) = (0usize, 0usize);
            loop {
                if s.c(tmp[ct as usize], a[ca as usize]) < 0.0 {
                    a[dest as usize] = a[ca as usize];
                    dest -= 1;
                    ca -= 1;
                    wa += 1;
                    len_a -= 1;
                    wb = 0;
                    if len_a == 0 {
                        break 'outer End::Succeed;
                    }
                    if wa >= min_gallop {
                        break;
                    }
                } else {
                    a[dest as usize] = tmp[ct as usize];
                    dest -= 1;
                    ct -= 1;
                    wb += 1;
                    len_b -= 1;
                    wa = 0;
                    if len_b == 1 {
                        break 'outer End::CopyA;
                    }
                    if wb >= min_gallop {
                        break;
                    }
                }
            }
            min_gallop += 1;
            let mut first = true;
            while wa >= MIN_GALLOP_WINS || wb >= MIN_GALLOP_WINS || first {
                first = false;
                min_gallop = (min_gallop - 1).max(1);
                s.min_gallop = min_gallop;
                let key = tmp[ct as usize];
                let k = gallop_right(s, a, key, base_a, len_a, len_a - 1);
                wa = len_a - k;
                if wa > 0 {
                    dest -= wa as isize;
                    ca -= wa as isize;
                    a.copy_within((ca + 1) as usize..(ca + 1) as usize + wa, (dest + 1) as usize);
                    len_a -= wa;
                    if len_a == 0 {
                        break 'outer End::Succeed;
                    }
                }
                a[dest as usize] = tmp[ct as usize];
                dest -= 1;
                ct -= 1;
                len_b -= 1;
                if len_b == 1 {
                    break 'outer End::CopyA;
                }
                let key = a[ca as usize];
                let k = gallop_left(s, &tmp, key, 0, len_b, len_b - 1);
                wb = len_b - k;
                if wb > 0 {
                    dest -= wb as isize;
                    ct -= wb as isize;
                    a[(dest + 1) as usize..(dest + 1) as usize + wb].copy_from_slice(&tmp[(ct + 1) as usize..(ct + 1) as usize + wb]);
                    len_b -= wb;
                    if len_b == 1 {
                        break 'outer End::CopyA;
                    }
                    if len_b == 0 {
                        break 'outer End::Succeed;
                    }
                }
                a[dest as usize] = a[ca as usize];
                dest -= 1;
                ca -= 1;
                len_a -= 1;
                if len_a == 0 {
                    break 'outer End::Succeed;
                }
            }
            min_gallop += 1;
            s.min_gallop = min_gallop;
        }
    };
    match end {
        End::Succeed => {
            if len_b > 0 {
                let at = (dest - (len_b as isize - 1)) as usize;
                a[at..at + len_b].copy_from_slice(&tmp[..len_b]);
            }
        }
        End::CopyA => {
            dest -= len_a as isize;
            ca -= len_a as isize;
            a.copy_within((ca + 1) as usize..(ca + 1) as usize + len_a, (dest + 1) as usize);
            a[dest as usize] = tmp[ct as usize];
        }
    }
}

fn merge_at<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, a: &mut [usize], i: usize) {
    let (mut base_a, mut len_a) = s.runs[i];
    let (base_b, mut len_b) = s.runs[i + 1];
    s.runs[i].1 = len_a + len_b;
    if i + 3 == s.runs.len() {
        s.runs[i + 1] = s.runs[i + 2];
    }
    s.runs.pop();
    let key_right = a[base_b];
    let k = gallop_right(s, a, key_right, base_a, len_a, 0);
    base_a += k;
    len_a -= k;
    if len_a == 0 {
        return;
    }
    let key_left = a[base_a + len_a - 1];
    len_b = gallop_left(s, a, key_left, base_b, len_b, len_b - 1);
    if len_b == 0 {
        return;
    }
    if len_a <= len_b {
        merge_low(s, a, base_a, len_a, base_b, len_b);
    } else {
        merge_high(s, a, base_a, len_a, base_b, len_b);
    }
}

fn run_ok(runs: &[(usize, usize)], n: usize) -> bool {
    if n < 2 {
        return true;
    }
    runs[n - 2].1 > runs[n - 1].1 + runs[n].1
}

fn merge_collapse<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, a: &mut [usize]) {
    while s.runs.len() > 1 {
        let mut n = s.runs.len() - 2;
        if !run_ok(&s.runs, n + 1) || !run_ok(&s.runs, n) {
            if s.runs[n - 1].1 < s.runs[n + 1].1 {
                n -= 1;
            }
            merge_at(s, a, n);
        } else if s.runs[n].1 <= s.runs[n + 1].1 {
            merge_at(s, a, n);
        } else {
            break;
        }
    }
}

fn merge_force_collapse<F: FnMut(usize, usize) -> f64>(s: &mut St<F>, a: &mut [usize]) {
    while s.runs.len() > 1 {
        let mut n = s.runs.len() - 2;
        if n > 0 && s.runs[n - 1].1 < s.runs[n + 1].1 {
            n -= 1;
        }
        merge_at(s, a, n);
    }
}

/// The order V8's sort leaves indices 0..n in under `cmp` (on the items they stand for).
pub fn js_order(n: usize, mut cmp: impl FnMut(usize, usize) -> f64) -> Vec<usize> {
    let mut a: Vec<usize> = (0..n).collect();
    if n < 2 {
        return a;
    }
    let mut s = St { cmp: &mut cmp, min_gallop: MIN_GALLOP_WINS, runs: vec![] };
    let mut low = 0usize;
    let mut remaining = n;
    let min = min_run(n);
    while remaining != 0 {
        let mut run = count_and_make_run(&mut s, &mut a, low, low + remaining);
        if run < min {
            let forced = min.min(remaining);
            binary_insertion(&mut s, &mut a, low, low + run, low + forced);
            run = forced;
        }
        s.runs.push((low, run));
        merge_collapse(&mut s, &mut a);
        low += run;
        remaining -= run;
    }
    merge_force_collapse(&mut s, &mut a);
    a
}

/// Sorts a vector the way V8's Array.prototype.sort would with this comparator.
pub fn js_sort<T>(v: &mut Vec<T>, mut cmp: impl FnMut(&T, &T) -> f64) {
    let order = js_order(v.len(), |i, j| cmp(&v[i], &v[j]));
    let mut slots: Vec<Option<T>> = v.drain(..).map(Some).collect();
    for i in order {
        v.push(slots[i].take().expect("each index once"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lcg(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *seed >> 33
    }

    #[test]
    fn sorts_like_a_stable_sort_for_a_true_order() {
        let mut seed = 7u64;
        for n in [0, 1, 2, 5, 63, 64, 65, 200, 1000, 5000] {
            let v: Vec<(u64, usize)> = (0..n).map(|i| (lcg(&mut seed) % 50, i)).collect();
            let mut a = v.clone();
            js_sort(&mut a, |p, q| p.0 as f64 - q.0 as f64);
            let mut b = v.clone();
            b.sort_by_key(|p| p.0);
            assert_eq!(a, b, "n = {n}");
        }
        // runs already in order, reversed, and with long winning streaks (the galloping)
        let mut v: Vec<i64> = (0..3000).map(|i| if i < 1500 { i * 2 } else { (i - 1500) * 2 + 1 }).collect();
        js_sort(&mut v, |p, q| (*p - *q) as f64);
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
        let mut r: Vec<i64> = (0..777).rev().collect();
        js_sort(&mut r, |p, q| (*p - *q) as f64);
        assert_eq!(r, (0..777).collect::<Vec<_>>());
    }

    #[test]
    fn a_loose_comparator_never_panics() {
        let mut seed = 3u64;
        let mut v: Vec<f64> = (0..2000).map(|_| (lcg(&mut seed) % 1000) as f64 / 10.0).collect();
        js_sort(&mut v, |p, q| if (p - q).abs() < 5.0 { 0.0 } else { q - p });
        assert_eq!(v.len(), 2000);
    }
}
