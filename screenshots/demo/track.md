# Reading the track

The watch records where we were every few seconds. Jon's script adds up the climbs, so that next year's plan starts from real numbers.

## Up and down

```python
import xml.etree.ElementTree as ET

GPX = {"gpx": "http://www.topografix.com/GPX/1/1"}


def climb(path: str) -> tuple[int, int]:
    """Metres up and down along a recorded track."""
    points = ET.parse(path).iterfind(".//gpx:trkpt/gpx:ele", GPX)
    heights = [float(point.text) for point in points]
    steps = [after - before for before, after in zip(heights, heights[1:])]
    up = sum(step for step in steps if step > 0)
    down = -sum(step for step in steps if step < 0)
    return round(up), round(down)
```

## Settings of the watch

```yaml
track: day-2.gpx
smooth: 5      # points
units: metric
```
