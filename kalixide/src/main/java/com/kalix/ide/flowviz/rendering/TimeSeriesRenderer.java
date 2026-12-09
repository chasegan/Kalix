package com.kalix.ide.flowviz.rendering;

import com.kalix.ide.flowviz.data.DataSet;
import com.kalix.ide.flowviz.data.SeriesRef;
import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.flowviz.style.LineStyle;
import com.kalix.ide.flowviz.style.SeriesMarker;
import com.kalix.ide.flowviz.style.SeriesStyleResolver;

import java.awt.BasicStroke;
import java.awt.Font;
import java.awt.FontMetrics;
import java.awt.Graphics2D;
import java.awt.Rectangle;
import java.awt.RenderingHints;
import java.awt.geom.Path2D;
import java.util.List;
import java.util.Map;
import java.util.function.Function;
import java.util.function.Predicate;

public class TimeSeriesRenderer {

    private final LODManager lodManager;
    private final List<SeriesRef> visibleSeries;
    private final Map<SeriesRef, SeriesRenderMode> seriesRenderModes;
    private final AxisRenderer axisRenderer;

    // Resolves each series to its colour + stroke at paint time (late-bound, so
    // palette edits propagate). Set by FlowVizPanel immediately after construction.
    private SeriesStyleResolver styleResolver;
    // Which series are drawn against the right axis; consulted only when the view has one
    private Predicate<SeriesRef> onRightAxis = ref -> false;

    // Rendering options
    private final boolean showDataPoints = false;
    private final boolean showGrid = true;
    private final boolean antiAliasing = true;

    // Gap handling: when connectAcrossGaps is false (default) the line breaks where consecutive
    // valid points are farther apart than the series' cadence allows, so missing data reads as a
    // hole rather than a straight bridge. Irregular series (no cadence) never break on spacing.
    // Orphan markers (off by default) mark isolated valid points that would otherwise be invisible
    // in line mode (no segment on either side).
    private boolean connectAcrossGaps = false;
    private boolean showOrphanMarkers = false;

    private LineShape lineShape = LineShape.STRAIGHT;

    // A time gap wider than nominalInterval * GAP_FACTOR is treated as missing data, not a sample.
    private static final double GAP_FACTOR = 1.5;

    public TimeSeriesRenderer(List<SeriesRef> visibleSeries) {
        this.lodManager = new LODManager();
        this.visibleSeries = visibleSeries;
        this.seriesRenderModes = new java.util.HashMap<>();
        this.axisRenderer = new AxisRenderer();
    }

    /** Sets the test for which series are drawn against the right (y2) axis. */
    public void setRightAxisTest(Predicate<SeriesRef> onRightAxis) {
        this.onRightAxis = onRightAxis;
    }

    /** Sets the resolver consulted for each series' colour and stroke. */
    public void setStyleResolver(SeriesStyleResolver styleResolver) {
        this.styleResolver = styleResolver;
    }
    
    /**
     * Paints the plot: grid, axes and their titles, series and border. The titles are
     * passed in at each paint, so they are always the ones the state holds now.
     *
     * @param panelWidth the width of the panel painted on, which the right axis' title stays inside
     */
    public void render(Graphics2D g2d, DataSet dataSet, ViewPort viewport, AxisTitleText titles, int panelWidth) {
        // Resolve the current theme's plot colours once per paint (never per draw call).
        PlotColors colors = PlotColors.fromUIManager();
        axisRenderer.clearTitleBounds();

        if (dataSet.isEmpty()) {
            renderEmptyState(g2d, viewport, colors);
            return;
        }

        // Set rendering hints
        if (antiAliasing) {
            g2d.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g2d.setRenderingHint(RenderingHints.KEY_STROKE_CONTROL, RenderingHints.VALUE_STROKE_PURE);
        }

        // Clear plot area
        g2d.setColor(colors.background);
        g2d.fillRect(viewport.getPlotX(), viewport.getPlotY(),
                    viewport.getPlotWidth(), viewport.getPlotHeight());

        // Calculate axis information once for both grid and axis drawing
        AxisRenderer.AxisInfo axisInfo = axisRenderer.calculateAxisInfo(viewport);

        // Draw grid
        if (showGrid) {
            axisRenderer.drawGrid(g2d, viewport, axisInfo, colors);
        }

        // Mark where a symmetric-log axis switches from linear to logarithmic. Part of the
        // axis, not the grid: without it 5->10 and 10->100 read as equal steps.
        axisRenderer.drawScaleThresholds(g2d, viewport, colors);

        // Draw axes
        axisRenderer.drawAxes(g2d, viewport, axisInfo, colors, titles.x(), titles.y());
        ViewPort y2View = viewport.hasY2() ? viewport.forY2() : null;
        if (y2View != null) {
            axisRenderer.drawRightValueAxis(g2d, y2View, colors, titles.y2(), panelWidth);
        }

        // Draw time series data in legend order (visibleSeries list order)
        for (SeriesRef ref : visibleSeries) {
            TimeSeriesData series = dataSet.getSeries(ref);
            if (series != null && styleResolver != null) {
                ViewPort seriesView = y2View != null && onRightAxis.test(ref) ? y2View : viewport;
                renderSeries(g2d, ref, series, seriesView, styleResolver.styleFor(ref));
            }
        }
        
        // Draw plot border
        drawPlotBorder(g2d, viewport, colors);
    }
    
    private void renderSeries(Graphics2D g2d, SeriesRef ref, TimeSeriesData series, ViewPort viewport, LineStyle style) {
        LODManager.RenderStrategy strategy = lodManager.determineRenderStrategy(ref, series, viewport);

        // Get render mode for this series (default to LINE)
        SeriesRenderMode renderMode = seriesRenderModes.getOrDefault(ref, SeriesRenderMode.LINE);

        // Largest time gap that still counts as a continuous line for this series.
        long gapThreshold = gapThresholdFor(series, connectAcrossGaps);

        // Colour carries opacity in its alpha channel; the stroke carries thickness
        // and dash. The LOD path inherits this colour but keeps its own fixed strokes.
        g2d.setColor(style.color());
        g2d.setStroke(style.stroke().toBasicStroke());

        if (strategy.useFullResolution) {
            renderFullResolution(g2d, series, viewport, strategy.indexRange, renderMode, gapThreshold,
                connectAcrossGaps);

            // Orphan markers: only needed in pure line mode, where an isolated valid point (broken
            // on both sides) would otherwise be invisible. When points are already drawn it shows
            // anyway, and when connecting across gaps there are no orphans. Separate guarded pass
            // over the visible range — nothing runs when off, and the visible count is bounded
            // (full-res only runs below the LOD density).
            boolean pointsDrawn = renderMode == SeriesRenderMode.POINTS
                || renderMode == SeriesRenderMode.LINE_AND_POINTS || showDataPoints;
            // A stepped series draws an isolated point as a horizontal line one cadence wide, so it
            // is already visible - unless the series is irregular and that line has zero width.
            // (If points aren't drawn, the mode is LINE, so the series is a line.)
            boolean isolatedStepVisible = lineShape == LineShape.STEPPED
                && series.getNominalIntervalMillis() > 0;
            if (showOrphanMarkers && !connectAcrossGaps && !pointsDrawn && !isolatedStepVisible) {
                drawLineOrphans(g2d, series, viewport, strategy.indexRange, gapThreshold, style);
            }
        } else {
            renderLOD(g2d, series, viewport, strategy.lodData, style, renderMode, connectAcrossGaps);

            // Band mode: an isolated live pixel column (dead on both sides) draws nothing, so the
            // orphan marker is the only way to surface it. LOD never draws per-point markers.
            if (showOrphanMarkers && !connectAcrossGaps) {
                drawLODOrphans(g2d, viewport, strategy.lodData, style);
            }
        }
    }

    /**
     * The largest time gap (ms) between consecutive valid points that is still drawn as a
     * continuous line. Beyond it the line breaks, surfacing missing data. Returns
     * {@link Long#MAX_VALUE} (never break on spacing) when the caller asked to connect across
     * gaps, or when the series is irregular and so has no cadence to judge a gap against.
     */
    static long gapThresholdFor(TimeSeriesData series, boolean connectAcrossGaps) {
        if (connectAcrossGaps) {
            return Long.MAX_VALUE;
        }
        long nominal = series.getNominalIntervalMillis();
        return nominal > 0 ? (long) (nominal * GAP_FACTOR) : Long.MAX_VALUE;
    }

    /** Whether no line segment should connect points {@code a} and {@code b}: either endpoint
     *  missing, or the time gap exceeds {@code gapThreshold}. Shared by the render loop and the
     *  orphan pass so they agree on exactly what a "break" is. */
    static boolean segmentBreaks(TimeSeriesData series, int a, int b, long gapThreshold) {
        boolean[] valid = series.getValidPoints();
        if (!valid[a] || !valid[b]) {
            return true;
        }
        long[] ts = series.getTimestamps();
        return (ts[b] - ts[a]) > gapThreshold;
    }

    /** A valid point with a break on both sides (or at the data boundary) — invisible in pure
     *  line mode, hence eligible for an orphan marker. */
    static boolean isOrphan(TimeSeriesData series, int i, long gapThreshold) {
        if (!series.getValidPoints()[i]) {
            return false;
        }
        int n = series.getPointCount();
        boolean leftBreak = (i == 0) || segmentBreaks(series, i - 1, i, gapThreshold);
        boolean rightBreak = (i == n - 1) || segmentBreaks(series, i, i + 1, gapThreshold);
        return leftBreak && rightBreak;
    }

    /** Where the step beginning at valid point {@code p} ends (ms), for a path that breaks after
     *  {@code p}. If the next array slot is within the gap threshold the step runs to it — so a
     *  missing value stored in the array leaves exactly its own slot blank. Otherwise (a time
     *  jump, or the end of the array) the step is one nominal interval wide; zero-width when the
     *  series is irregular and has no cadence. */
    static long stepEnd(TimeSeriesData series, int p, long gapThreshold, long nominal) {
        long[] ts = series.getTimestamps();
        if (p + 1 < ts.length && (ts[p + 1] - ts[p]) <= gapThreshold) {
            return ts[p + 1];
        }
        return ts[p] + nominal;
    }

    private void renderFullResolution(Graphics2D g2d, TimeSeriesData series, ViewPort viewport,
                                    TimeSeriesData.IndexRange indexRange, SeriesRenderMode renderMode,
                                    long gapThreshold, boolean connectAcrossGaps) {
        if (indexRange.isEmpty()) return;

        long[] timestamps = series.getTimestamps();
        double[] values = series.getValues();
        boolean[] validPoints = series.getValidPoints();

        // Define clipping bounds
        int clipLeft = viewport.getPlotX();
        int clipRight = viewport.getPlotX() + viewport.getPlotWidth();
        int clipTop = viewport.getPlotY();
        int clipBottom = viewport.getPlotY() + viewport.getPlotHeight();

        // Extend index range to include boundary connection points
        int extendedStartIndex = Math.max(0, indexRange.startIndex - 1);
        int extendedEndIndex = Math.min(timestamps.length, indexRange.endIndex + 1);

        // Determine if we should draw lines and/or points
        boolean drawLines = renderMode == SeriesRenderMode.LINE
                            || renderMode == SeriesRenderMode.LINE_AND_POINTS;
        boolean drawPoints = renderMode == SeriesRenderMode.POINTS
                             || renderMode == SeriesRenderMode.LINE_AND_POINTS
                             || showDataPoints;
        boolean drawStepped = drawLines && lineShape == LineShape.STEPPED;
        // Step width at a break; gapThreshold is MAX when bridging, so read the cadence directly.
        long nominal = series.getNominalIntervalMillis();

        Path2D.Double path = null;
        if (drawLines) {
            path = new Path2D.Double();
        }
        boolean pathStarted = false;
        int prevScreenX = 0, prevScreenY = 0;
        long prevTimestamp = 0;
        int prevIndex = -1;

        for (int i = extendedStartIndex; i < extendedEndIndex; i++) {
            if (!validPoints[i]) {
                // Missing value - break the path, unless we're bridging across all gaps (then we
                // simply skip the point and let the next valid point continue the line; for a
                // stepped series that holds the last value until the next valid point).
                if (!connectAcrossGaps) {
                    if (drawStepped && pathStarted) {
                        closeStep(path, series, viewport, prevIndex, prevScreenX, prevScreenY,
                                  gapThreshold, nominal, clipLeft, clipRight, clipTop, clipBottom);
                    }
                    pathStarted = false;
                }
                continue;
            }

            long timestamp = timestamps[i];
            double value = values[i];

            int screenX = viewport.timeToScreenX(timestamp);
            int screenY = viewport.valueToScreenY(value);

            if (drawLines) {
                // Break the line where the gap to the previous valid point exceeds the cadence:
                // that span is missing data and should read as a hole, not a straight bridge.
                // (Missing/NaN points already broke the path via the validPoints check above.)
                boolean gapBreak = pathStarted && (timestamp - prevTimestamp) > gapThreshold;

                if (drawStepped) {
                    // Each value holds from its own timestamp to the start of the next step.
                    // The horizontal line's end and the vertical join both use the next point's
                    // timestamp-derived screen X, so rounding can't open a gap between them.
                    if (pathStarted && !gapBreak) {
                        // Extend from previous step horizontally, then the vertical connection.
                        drawClippedLine(path, prevScreenX, prevScreenY, screenX, prevScreenY,
                                        clipLeft, clipRight, clipTop, clipBottom);
                        drawClippedLine(path, screenX, prevScreenY, screenX, screenY,
                                        clipLeft, clipRight, clipTop, clipBottom);
                    } else {
                        if (gapBreak) {
                            closeStep(path, series, viewport, prevIndex, prevScreenX, prevScreenY,
                                      gapThreshold, nominal, clipLeft, clipRight, clipTop, clipBottom);
                        }
                        path.moveTo(screenX, screenY);
                        pathStarted = true;
                    }
                } else if (!pathStarted || gapBreak) {
                    // Start new path segment
                    // Always start the path, even if the point is outside bounds
                    // The clipping will handle drawing only the visible portion
                    path.moveTo(screenX, screenY);
                    pathStarted = true;
                } else {
                    // Draw line from previous point to current point with clipping
                    drawClippedLine(path, prevScreenX, prevScreenY, screenX, screenY,
                                    clipLeft, clipRight, clipTop, clipBottom);
                }
            }

            prevScreenX = screenX;
            prevScreenY = screenY;
            prevTimestamp = timestamp;
            prevIndex = i;

            // Draw data points if enabled and point is visible (only for original range)
            if (drawPoints &&
                i >= indexRange.startIndex && i < indexRange.endIndex &&
                isPointInBounds(screenX, screenY, clipLeft, clipRight, clipTop, clipBottom)) {
                // Same dot diameter as SeriesMarker; colour is already set for this series, so we
                // don't re-set it per point (this is the hot loop).
                int d = SeriesMarker.DIAMETER;
                g2d.fillOval(screenX - d / 2, screenY - d / 2, d, d);
            }
        }

        // Final step - extend horizontally to end
        if (drawStepped && pathStarted) {
            closeStep(path, series, viewport, prevIndex, prevScreenX, prevScreenY,
                      gapThreshold, nominal, clipLeft, clipRight, clipTop, clipBottom);
        }

        if (drawLines && path != null) {
            g2d.draw(path);
        }
    }

    /** Draws the horizontal line of the step starting at valid point {@code p}, where the path breaks
     *  after it. See {@link #stepEnd}. */
    private void closeStep(Path2D.Double path, TimeSeriesData series, ViewPort viewport, int p,
                           int screenX, int screenY, long gapThreshold, long nominal,
                           int clipLeft, int clipRight, int clipTop, int clipBottom) {
        long end = stepEnd(series, p, gapThreshold, nominal);
        if (end <= series.getTimestamps()[p]) {
            return;
        }
        int endX = viewport.timeToScreenX(end);
        drawClippedLine(path, screenX, screenY, endX, screenY, clipLeft, clipRight, clipTop, clipBottom);
    }

    private boolean isPointInBounds(int x, int y, int left, int right, int top, int bottom) {
        return x >= left && x <= right && y >= top && y <= bottom;
    }

    private void drawClippedLine(Path2D.Double path, int x1, int y1, int x2, int y2,
                                int clipLeft, int clipRight, int clipTop, int clipBottom) {
        // Perform line clipping using Cohen-Sutherland algorithm
        LineClipResult result = clipLine(x1, y1, x2, y2, clipLeft, clipRight, clipTop, clipBottom);

        if (result.visible) {
            // Determine if we need to start a new path segment or continue existing one
            boolean p1Inside = isPointInBounds(x1, y1, clipLeft, clipRight, clipTop, clipBottom);
            boolean p2Inside = isPointInBounds(x2, y2, clipLeft, clipRight, clipTop, clipBottom);

            if (p1Inside && p2Inside) {
                // Both points inside - continue path normally
                path.lineTo(result.x2, result.y2);
            } else if (!p1Inside && p2Inside) {
                // P1 outside, P2 inside - move to clipped start point and draw to end
                path.moveTo(result.x1, result.y1);
                path.lineTo(result.x2, result.y2);
            } else if (p1Inside && !p2Inside) {
                // P1 inside, P2 outside - continue to clipped end point
                path.lineTo(result.x2, result.y2);
            } else {
                // Both points outside but line crosses visible area
                path.moveTo(result.x1, result.y1);
                path.lineTo(result.x2, result.y2);
            }
        }
        // If line is not visible, don't draw anything
    }

    private static class LineClipResult {
        boolean visible;
        int x1, y1, x2, y2;

        LineClipResult(boolean visible, int x1, int y1, int x2, int y2) {
            this.visible = visible;
            this.x1 = x1; this.y1 = y1;
            this.x2 = x2; this.y2 = y2;
        }
    }

    private LineClipResult clipLine(int x1, int y1, int x2, int y2,
                                   int clipLeft, int clipRight, int clipTop, int clipBottom) {
        // Cohen-Sutherland outcodes
        int outcode1 = computeOutcode(x1, y1, clipLeft, clipRight, clipTop, clipBottom);
        int outcode2 = computeOutcode(x2, y2, clipLeft, clipRight, clipTop, clipBottom);

        while (true) {
            if ((outcode1 | outcode2) == 0) {
                // Both points inside
                return new LineClipResult(true, x1, y1, x2, y2);
            } else if ((outcode1 & outcode2) != 0) {
                // Both points outside same boundary
                return new LineClipResult(false, 0, 0, 0, 0);
            } else {
                // Line crosses boundary - clip it
                int outcodeOut = (outcode1 != 0) ? outcode1 : outcode2;
                int x, y;

                if ((outcodeOut & 8) != 0) { // Top
                    x = x1 + (x2 - x1) * (clipTop - y1) / (y2 - y1);
                    y = clipTop;
                } else if ((outcodeOut & 4) != 0) { // Bottom
                    x = x1 + (x2 - x1) * (clipBottom - y1) / (y2 - y1);
                    y = clipBottom;
                } else if ((outcodeOut & 2) != 0) { // Right
                    y = y1 + (y2 - y1) * (clipRight - x1) / (x2 - x1);
                    x = clipRight;
                } else { // Left
                    y = y1 + (y2 - y1) * (clipLeft - x1) / (x2 - x1);
                    x = clipLeft;
                }

                if (outcodeOut == outcode1) {
                    x1 = x; y1 = y;
                    outcode1 = computeOutcode(x1, y1, clipLeft, clipRight, clipTop, clipBottom);
                } else {
                    x2 = x; y2 = y;
                    outcode2 = computeOutcode(x2, y2, clipLeft, clipRight, clipTop, clipBottom);
                }
            }
        }
    }

    private int computeOutcode(int x, int y, int clipLeft, int clipRight, int clipTop, int clipBottom) {
        int code = 0;
        if (x < clipLeft) code |= 1;      // Left
        else if (x > clipRight) code |= 2; // Right
        if (y < clipTop) code |= 8;       // Top
        else if (y > clipBottom) code |= 4; // Bottom
        return code;
    }
    
    /** Fixed stroke for the vertical range connectors - a band-fill aid, not the line. */
    private static final BasicStroke LOD_CONNECTOR_STROKE = new BasicStroke(0.5f);
    /** Stroke for per-column range bars when a scatter (POINTS) series exceeds LOD density. */
    private static final BasicStroke LOD_POINTS_BAR_STROKE = new BasicStroke(1.0f);

    private void renderLOD(Graphics2D g2d, TimeSeriesData series, ViewPort viewport,
                          LODManager.LODData lodData, LineStyle style,
                          SeriesRenderMode renderMode, boolean connectAcrossGaps) {
        double[][] minMaxBands = lodData.minMaxBands;
        boolean[] hasValidData = lodData.hasValidData;

        // Define clipping bounds
        int clipLeft = viewport.getPlotX();
        int clipRight = viewport.getPlotX() + viewport.getPlotWidth();
        int clipTop = viewport.getPlotY();
        int clipBottom = viewport.getPlotY() + viewport.getPlotHeight();

        // A scatter (POINTS) series must not sprout connected envelope lines above the
        // LOD threshold - that would redraw a point cloud as two joined outlines,
        // misrepresenting the data. It gets only the per-column range bars below.
        boolean drawEnvelope = renderMode != SeriesRenderMode.POINTS;

        // The min/max outlines are the series' line, so they take its custom stroke
        // (thickness + dash). The vertical connectors below keep their own fixed
        // strokes — they are a band-fill aid, not the line itself.
        g2d.setStroke(style.stroke().toBasicStroke());

        // First pass: draw connected envelope (upper and lower bounds)
        Path2D.Double upperPath = new Path2D.Double();
        Path2D.Double lowerPath = new Path2D.Double();

        boolean upperPathStarted = false;
        boolean lowerPathStarted = false;

        // Build continuous envelope paths with clipping
        for (int pixelX = 0; pixelX < lodData.pixelWidth; pixelX++) {
            if (!hasValidData[pixelX]) {
                // Gap in data - break the paths, unless we're bridging across all gaps (then the
                // envelope continues straight to the next live column).
                if (!connectAcrossGaps) {
                    upperPathStarted = false;
                    lowerPathStarted = false;
                }
                continue;
            }

            double minValue = minMaxBands[pixelX][0];
            double maxValue = minMaxBands[pixelX][1];

            int screenX = viewport.getPlotX() + pixelX;
            int minScreenY = viewport.valueToScreenY(maxValue);  // Note: Y is inverted
            int maxScreenY = viewport.valueToScreenY(minValue);

            // Clip Y coordinates to plot bounds
            minScreenY = Math.max(clipTop, Math.min(clipBottom, minScreenY));
            maxScreenY = Math.max(clipTop, Math.min(clipBottom, maxScreenY));

            // Only draw if X coordinate is within bounds
            if (screenX >= clipLeft && screenX <= clipRight) {
                // Add to upper path (max values)
                if (!upperPathStarted) {
                    upperPath.moveTo(screenX, minScreenY);
                    upperPathStarted = true;
                } else {
                    upperPath.lineTo(screenX, minScreenY);
                }

                // Add to lower path (min values)
                if (!lowerPathStarted) {
                    lowerPath.moveTo(screenX, maxScreenY);
                    lowerPathStarted = true;
                } else {
                    lowerPath.lineTo(screenX, maxScreenY);
                }
            } else {
                // Outside X bounds - break paths
                upperPathStarted = false;
                lowerPathStarted = false;
            }
        }

        // Draw the envelope paths (skipped for scatter series)
        if (drawEnvelope) {
            g2d.draw(upperPath);
            g2d.draw(lowerPath);
        }

        // Second pass: vertical range bars. For line series these are connectors drawn
        // only where the column's range is visually significant; for scatter series
        // they are the sole representation, so every live column draws (a 1px mark
        // when the column's range rounds to nothing). One stroke set per pass - the
        // old per-column stroke allocation cost two BasicStrokes per pixel column.
        g2d.setStroke(drawEnvelope ? LOD_CONNECTOR_STROKE : LOD_POINTS_BAR_STROKE);

        for (int pixelX = 0; pixelX < lodData.pixelWidth; pixelX++) {
            if (!hasValidData[pixelX]) continue;

            double minValue = minMaxBands[pixelX][0];
            double maxValue = minMaxBands[pixelX][1];

            int screenX = viewport.getPlotX() + pixelX;

            // Only draw if X coordinate is within bounds
            if (screenX >= clipLeft && screenX <= clipRight) {
                int minScreenY = viewport.valueToScreenY(maxValue);  // Note: Y is inverted
                int maxScreenY = viewport.valueToScreenY(minValue);

                // Clip Y coordinates to plot bounds
                minScreenY = Math.max(clipTop, Math.min(clipBottom, minScreenY));
                maxScreenY = Math.max(clipTop, Math.min(clipBottom, maxScreenY));

                if (!drawEnvelope || Math.abs(maxScreenY - minScreenY) > 3) {
                    g2d.drawLine(screenX, minScreenY, screenX, maxScreenY);
                }
            }
        }
    }

    /** Draws a marker on each visible orphan point (line mode). Guarded, bounded pass: only
     *  invoked when the toggle is on, and full-resolution rendering runs only below the LOD
     *  density, so the visible point count is bounded. */
    private void drawLineOrphans(Graphics2D g2d, TimeSeriesData series, ViewPort viewport,
                                 TimeSeriesData.IndexRange indexRange, long gapThreshold, LineStyle style) {
        long[] timestamps = series.getTimestamps();
        double[] values = series.getValues();

        int clipLeft = viewport.getPlotX();
        int clipRight = clipLeft + viewport.getPlotWidth();
        int clipTop = viewport.getPlotY();
        int clipBottom = clipTop + viewport.getPlotHeight();

        for (int i = indexRange.startIndex; i < indexRange.endIndex; i++) {
            if (!isOrphan(series, i, gapThreshold)) {
                continue;
            }
            int screenX = viewport.timeToScreenX(timestamps[i]);
            int screenY = viewport.valueToScreenY(values[i]);
            if (isPointInBounds(screenX, screenY, clipLeft, clipRight, clipTop, clipBottom)) {
                SeriesMarker.paint(g2d, style, screenX, screenY);
            }
        }
    }

    /** Draws a marker on each isolated live pixel column (band/LOD mode) — one with no live
     *  neighbour on either side, which the envelope paths render as nothing. */
    private void drawLODOrphans(Graphics2D g2d, ViewPort viewport, LODManager.LODData lodData, LineStyle style) {
        boolean[] hasValidData = lodData.hasValidData;
        double[][] bands = lodData.minMaxBands;
        int width = lodData.pixelWidth;

        int clipTop = viewport.getPlotY();
        int clipBottom = clipTop + viewport.getPlotHeight();

        for (int x = 0; x < width; x++) {
            if (!hasValidData[x]) {
                continue;
            }
            boolean leftDead = (x == 0) || !hasValidData[x - 1];
            boolean rightDead = (x == width - 1) || !hasValidData[x + 1];
            if (!(leftDead && rightDead)) {
                continue;
            }
            int screenX = viewport.getPlotX() + x;
            double mid = (bands[x][0] + bands[x][1]) / 2.0;
            int screenY = Math.max(clipTop, Math.min(clipBottom, viewport.valueToScreenY(mid)));
            SeriesMarker.paint(g2d, style, screenX, screenY);
        }
    }

    private void drawPlotBorder(Graphics2D g2d, ViewPort viewport, PlotColors colors) {
        g2d.setColor(colors.axis);
        g2d.setStroke(new BasicStroke(1.0f));
        g2d.drawRect(viewport.getPlotX(), viewport.getPlotY(),
                    viewport.getPlotWidth(), viewport.getPlotHeight());
    }
    
    private static final String[] EMPTY_STATE_LINES = {
        "# If you stare into the Abyss long enough,",
        "# the Abyss stares back at you. - Friedrich Nietzsche"
    };

    private void renderEmptyState(Graphics2D g2d, ViewPort viewport, PlotColors colors) {
        g2d.setColor(colors.emptyForeground);
        g2d.setFont(new Font("Arial", Font.ITALIC, 14));
        FontMetrics fm = g2d.getFontMetrics();

        // Centre the multi-line quote as a block within the plot area.
        int lineHeight = fm.getHeight();
        int centerX = viewport.getPlotX() + viewport.getPlotWidth() / 2;
        int blockTop = viewport.getPlotY()
            + (viewport.getPlotHeight() - lineHeight * EMPTY_STATE_LINES.length) / 2;

        for (int i = 0; i < EMPTY_STATE_LINES.length; i++) {
            String line = EMPTY_STATE_LINES[i];
            int lineX = centerX - fm.stringWidth(line) / 2;
            int lineY = blockTop + i * lineHeight + fm.getAscent();
            g2d.drawString(line, lineX, lineY);
        }
    }
    

    /** How far a value axis' labels and title reach out from the plot; see {@link AxisRenderer#valueAxisReach}. */
    public int valueAxisReach(ViewPort view, Function<Font, FontMetrics> metrics) {
        return axisRenderer.valueAxisReach(view, metrics);
    }

    /** Forgets where the titles were, for a paint that does not call {@link #render}. */
    public void clearTitleBounds() {
        axisRenderer.clearTitleBounds();
    }

    /** Where the X title was last painted, padded for the pointer; null when it was not. */
    public Rectangle xTitleBounds() {
        return axisRenderer.xTitleBounds();
    }

    /** Where the left Y title was last painted, padded for the pointer; null when it was not. */
    public Rectangle yTitleBounds() {
        return axisRenderer.yTitleBounds();
    }

    /** Where the right Y title was last painted, padded for the pointer; null when it was not. */
    public Rectangle y2TitleBounds() {
        return axisRenderer.y2TitleBounds();
    }

    // Gap handling
    public void setConnectAcrossGaps(boolean connect) { this.connectAcrossGaps = connect; }
    public boolean isConnectAcrossGaps() { return connectAcrossGaps; }
    public void setShowOrphanMarkers(boolean show) { this.showOrphanMarkers = show; }
    public boolean isShowOrphanMarkers() { return showOrphanMarkers; }
    public void setLineShape(LineShape shape) { this.lineShape = shape; }
    public LineShape getLineShape() { return lineShape; }

    // Series render mode management
    public void setSeriesRenderMode(SeriesRef seriesRef, SeriesRenderMode renderMode) {
        if (renderMode == null) {
            seriesRenderModes.remove(seriesRef);
        } else {
            seriesRenderModes.put(seriesRef, renderMode);
        }
    }

    public SeriesRenderMode getSeriesRenderMode(SeriesRef seriesRef) {
        return seriesRenderModes.getOrDefault(seriesRef, SeriesRenderMode.LINE);
    }

    public void clearSeriesRenderModes() {
        seriesRenderModes.clear();
    }

    // Cache management
    public void clearCache() { lodManager.clearCache(); }
}