---
title: "Inverted Pyramid Storage Tables"
---

# Inverted pyramid storage tables

Known volume and surface area values (or the volume and depth) are enough to fully specify the dimensions of an inverted pyramid. From these we can derive a piecewise-linear storage table that approximates the shape. This is available in the editor’s right-click menu in Kalix IDE.

If `hmax` and `Vmax` are known:

`Amax=hmax3Vmax`

If `Amax` and `Vmax` are known:

`hmax=Amax3Vmax`

If `Amax` and `hmax` are known:

`Vmax=3Amaxhmax`

The following points apply when a table represents an inverted-pyramid storage:

- Linear interpolation between levels gives small errors compared to an exact pyramid. This is because height, area and volume are not proportional to each other for such a shape. Width is proportional to height, area goes as height^2 and volume goes as height^3.

- We therefore need a number of table rows, *n*, that has enough resolution to keep the interpolation error acceptably low. If we build a table with `n=5` heights `h` evenly spaced between the minimum and maximum height, our relative error in area is not more than ~10 (except at the very bottom of the table).

- `Across-sectional=(hmaxh)2Amax`

- \*Height refers to height above the minimum height (if it is not already = 0).
