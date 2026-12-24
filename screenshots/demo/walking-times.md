# Walking times

A map gives the distance $s$, the climb $h_\uparrow$ and the descent $h_\downarrow$. On a mountain path a group walks 4 km, climbs 300 m or descends 500 m in an hour:

$$t_s = \frac{s}{4}, \qquad t_h = \frac{h_\uparrow}{300} + \frac{h_\downarrow}{500}, \qquad t = \max(t_s, t_h) + \frac{\min(t_s, t_h)}{2}$$

```python
def walking_time(km: float, up: float, down: float) -> float:
    """Hours for one stage, without breaks."""
    along = km / 4
    height = up / 300 + down / 500
    return max(along, height) + min(along, height) / 2
```

| Day | Distance | Up | Down | Along | Height | Time |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 9 km | 850 m | 50 m | 2.25 h | 2.93 h | **4.06 h** |
| 2 | 11 km | 700 m | 600 m | 2.75 h | 3.53 h | **4.91 h** |
| 3 | 12 km | 150 m | 1050 m | 3.00 h | 2.60 h | **4.30 h** |

## What it leaves out

Breaks, snow and heavy rucksacks. We add an hour a day.
