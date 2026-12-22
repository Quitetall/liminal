---
title: Rating maths
---

# Rating maths

The club uses the Elo system. I wanted to know what a game is worth
before I play it, so here are the sums.

## Expected score

If my rating is $R_A$ and my opponent's is $R_B$, my expected score is

$$E_A = \frac{1}{1 + 10^{(R_B - R_A)/400}}$$

A win scores 1, a draw ½ and a loss 0. Two players with the same rating
each expect ½. A difference of 400 points means the stronger player
expects about 0.91.

## The update

After the game my new rating is

$$R_A' = R_A + K\,(S_A - E_A)$$

where $S_A$ is what I actually scored. The club uses $K = 32$ for
everyone under 2100.

## After Thursday

I was 1180 and Oskar is 1420, so $R_B - R_A = 240$ and

$$E_A = \frac{1}{1 + 10^{0.6}} \approx \frac{1}{1 + 3.98} \approx 0.20$$

I lost, so $S_A = 0$, and the change is $32 \times (0 - 0.20) \approx -6.4$.
New rating: 1174. A win would have been worth about $+25.6$, which is
the consolation: the sums expected me to lose.

| Result | Score | Change |
|---|---:|---:|
| Win | 1 | +25.6 |
| Draw | ½ | +9.6 |
| Loss | 0 | −6.4 |

The game itself is in [club night](club-night.md).
