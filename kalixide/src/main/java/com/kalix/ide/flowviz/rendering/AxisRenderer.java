package com.kalix.ide.flowviz.rendering;

import com.kalix.ide.flowviz.transform.XAxisType;
import com.kalix.ide.flowviz.style.DashStyle;
import com.kalix.ide.flowviz.transform.YAxisScale;
import com.kalix.ide.utils.TimeFormatUtil;

import java.awt.BasicStroke;
import java.awt.Font;
import java.awt.FontMetrics;
import java.awt.Graphics2D;
import java.awt.Rectangle;
import java.util.ArrayList;
import java.util.List;
import java.util.OptionalDouble;
import java.util.function.DoubleUnaryOperator;
import java.util.function.Function;

import static com.kalix.ide.flowviz.transform.PlotTypeTransformer.PERCENTILE_SCALE;

/**
 * Handles rendering of grid lines, axis ticks, and axis labels for time series plots.
 * Works in conjunction with TemporalAxisCalculator to provide synchronized
 * grid and axis rendering.
 */
public class AxisRenderer {

    // Constants for rendering
    private static final float GRID_STROKE_WIDTH = 0.5f;
    private static final float AXIS_STROKE_WIDTH = 1.0f;
    private static final int MIN_TARGET_TICKS = 3;
    private static final int VALUE_AXIS_MIN_SPACING = 40;
    private static final int TICK_MARK_LENGTH = 5;
    private static final int TIME_LABEL_OFFSET = 18;
    private static final int VALUE_LABEL_OFFSET = 8;
    private static final int TIME_TITLE_OFFSET = 40;
    private static final Font LABEL_FONT = new Font("Arial", Font.PLAIN, 10);
    private static final Font TITLE_FONT = new Font("Arial", Font.BOLD, 12);
    // From a value axis' widest tick label to its title's baseline
    private static final int Y_TITLE_GAP = 15;
    // The closest a value axis' title comes to the panel's edge
    private static final int TITLE_EDGE_INSET = 2;
    // How far outside its glyphs a title still takes the pointer
    private static final int TITLE_HIT_PADDING = 4;

    /** Round mantissas to place within each decade of a LOG axis, densest set first. */
    private static final double[][] LOG_DECADE_SUBDIVISIONS = {
        {1, 2, 3, 4, 5, 6, 7, 8, 9},
        {1, 2, 5},
        {1},
    };
    /** Slack for a tick sitting on a viewport edge, in decades (log10 rounding). */
    private static final double LOG_TICK_EPSILON = 1e-9;
    /** Widest LOG view (in decades, a factor of ~3) on which even data-space steps still read evenly. */
    private static final double LOG_EVEN_STEPS_MAX_DECADES = 0.5;
    /** Coarse decade steps, 1-2-5 per decade: 2, 5, 10, 20, 50... so no rung is more than 2.5x the last. */
    private static final double[] COARSE_DECADE_STEPS = {2, 5, 10};
    /** How far the threshold marker is shifted from the grid colour, towards the foreground. */
    private static final int THRESHOLD_CONTRAST_SHIFT = 80;
    private static final BasicStroke THRESHOLD_STROKE = new BasicStroke(GRID_STROKE_WIDTH,
        BasicStroke.CAP_BUTT, BasicStroke.JOIN_MITER, 10.0f, DashStyle.DASHED.dashArray(), 0.0f);

    private final TemporalAxisCalculator temporalCalculator;

    // Decimal places for NUMERIC x-axis labels, computed per draw call
    private int numericDecimalPlaces;

    // Where each title was last drawn, in the panel's coordinates; null when it was not
    private Rectangle xTitleBounds;
    private Rectangle yTitleBounds;
    private Rectangle y2TitleBounds;

    public AxisRenderer() {
        this.temporalCalculator = new TemporalAxisCalculator();
    }

    /**
     * Contains pre-calculated axis information to avoid duplicate calculations.
     */
    public static class AxisInfo {
        public final List<Long> timeTicks;
        public final List<Double> valueTicks;
        public final long timeRangeMs;

        public AxisInfo(List<Long> timeTicks, List<Double> valueTicks, long timeRangeMs) {
            this.timeTicks = timeTicks;
            this.valueTicks = valueTicks;
            this.timeRangeMs = timeRangeMs;
        }
    }

    /**
     * Calculates optimal axis tick positions for both time and value axes.
     *
     * @param viewport The current viewport
     * @return AxisInfo containing tick positions and time range
     */
    public AxisInfo calculateAxisInfo(ViewPort viewport) {
        List<Long> timeTicks;

        // Calculate X-axis ticks based on axis type
        if (viewport.getXAxisType() == XAxisType.PERCENTILE) {
            timeTicks = calculatePercentileTicks(viewport);
        } else if (viewport.getXAxisType() == XAxisType.COUNT) {
            timeTicks = calculateCountTicks(viewport);
        } else if (viewport.getXAxisType() == XAxisType.NUMERIC) {
            timeTicks = calculateNumericTicks(viewport);
        } else {
            // TIME: Calculate time ticks using temporal boundaries
            timeTicks = temporalCalculator.calculateTemporalBoundaryTicks(
                viewport.getStartTimeMs(), viewport.getEndTimeMs(), viewport.getPlotWidth());
        }

        // Calculate value ticks using nice intervals
        List<Double> valueTicks = calculateValueTicks(viewport);

        long timeRangeMs = viewport.getTimeRangeMs();

        return new AxisInfo(timeTicks, valueTicks, timeRangeMs);
    }

    /**
     * Calculates optimal percentile tick positions for exceedance plots.
     * Returns fake timestamps that represent percentile values.
     */
    private List<Long> calculatePercentileTicks(ViewPort viewport) {
        List<Long> ticks = new ArrayList<>();

        // Convert fake timestamps back to percentiles
        double startPercentile = (double) viewport.getStartTimeMs() / PERCENTILE_SCALE;
        double endPercentile = (double) viewport.getEndTimeMs() / PERCENTILE_SCALE;
        double range = endPercentile - startPercentile;

        // Choose tick interval based on zoom level
        double tickInterval;
        if (range > 80) {
            tickInterval = 20.0;  // 0, 20, 40, 60, 80, 100
        } else if (range > 40) {
            tickInterval = 10.0;  // 0, 10, 20, ..., 100
        } else if (range > 20) {
            tickInterval = 5.0;   // 0, 5, 10, ..., 100
        } else if (range > 10) {
            tickInterval = 2.0;   // 0, 2, 4, ..., 100
        } else {
            tickInterval = 1.0;   // 0, 1, 2, ..., 100
        }

        // Generate ticks
        double currentPercentile = Math.floor(startPercentile / tickInterval) * tickInterval;
        while (currentPercentile <= endPercentile + tickInterval / 2) {
            if (currentPercentile >= 0 && currentPercentile <= 100) {
                // Convert percentile to fake timestamp
                long fakeTimestamp = (long) (currentPercentile * PERCENTILE_SCALE);
                ticks.add(fakeTimestamp);
            }
            currentPercentile += tickInterval;
        }

        return ticks;
    }

    /**
     * Calculates optimal count tick positions for iteration/evaluation plots.
     * For COUNT axis type, timestamps represent actual count values.
     */
    private List<Long> calculateCountTicks(ViewPort viewport) {
        List<Long> ticks = new ArrayList<>();

        long startCount = viewport.getStartTimeMs();
        long endCount = viewport.getEndTimeMs();
        long range = endCount - startCount;

        if (range <= 0) return ticks;

        // Choose tick interval based on range
        long tickInterval;
        if (range > 10000) {
            tickInterval = roundToNiceCount(range / 5);  // ~5 ticks
        } else if (range > 1000) {
            tickInterval = roundToNiceCount(range / 8);  // ~8 ticks
        } else if (range > 100) {
            tickInterval = roundToNiceCount(range / 10); // ~10 ticks
        } else if (range > 20) {
            tickInterval = 10;
        } else if (range > 10) {
            tickInterval = 5;
        } else {
            tickInterval = 1;
        }

        // Generate ticks
        long currentCount = (startCount / tickInterval) * tickInterval;
        while (currentCount <= endCount) {
            if (currentCount >= 0) {
                ticks.add(currentCount);
            }
            currentCount += tickInterval;
        }

        return ticks;
    }

    /**
     * Calculates optimal tick positions for a numeric (non-time, non-percentile) X-axis.
     * Fake timestamps encode real values via NUMERIC_SCALE.
     */
    private List<Long> calculateNumericTicks(ViewPort viewport) {
        List<Long> ticks = new ArrayList<>();

        long scale = com.kalix.ide.flowviz.transform.PlotTypeTransformer.NUMERIC_SCALE;

        // Decode fake timestamps back to real values
        double startValue = (double) viewport.getStartTimeMs() / scale;
        double endValue = (double) viewport.getEndTimeMs() / scale;
        double range = endValue - startValue;

        if (range <= 0) return ticks;

        // Same nice, counted placement as the value axis. Counted matters here too: a
        // double-mass plot encodes cumulative volume x 1e6, and at large volumes zoomed
        // tight the interval drops under half an ulp, where an accumulating loop spins.
        int targetTicks = Math.max(MIN_TARGET_TICKS, Math.min(10, viewport.getPlotWidth() / 80));
        for (double value : evenTicks(startValue, endValue, targetTicks, DoubleUnaryOperator.identity())) {
            ticks.add((long) (value * scale));
        }
        return ticks;
    }

    /**
     * Rounds a count interval to a nice number (1, 2, 5, 10, 20, 50, 100, ...).
     */
    private long roundToNiceCount(long interval) {
        if (interval <= 0) return 1;

        long magnitude = (long) Math.pow(10, Math.floor(Math.log10(interval)));
        long normalizedInterval = interval / magnitude;

        if (normalizedInterval <= 1) return magnitude;
        if (normalizedInterval <= 2) return 2 * magnitude;
        if (normalizedInterval <= 5) return 5 * magnitude;
        return 10 * magnitude;
    }

    /**
     * Calculates the value axis tick positions for the viewport's scale.
     *
     * <p>LINEAR and SQRT space ticks evenly in transformed space, so they land evenly on
     * screen. LOG places them at values a modeller reads as round (see {@link #logTicks});
     * even spacing in log space would label 10^0.5 as 31.62 whenever the nice interval
     * fell below one decade -- correct positions, unreadable numbers. SYMLOG does the same
     * per region (see {@link #symlogTicks}).</p>
     *
     * @param viewport The current viewport
     * @return List of value tick positions (in data space)
     */
    public List<Double> calculateValueTicks(ViewPort viewport) {
        // Transformed bounds (viewport handles invalid bounds gracefully)
        double transformedMin = viewport.getTransformedMin();
        double transformedMax = viewport.getTransformedMax();
        // A non-finite bound (padding overflowed past 1e308) gives an empty axis, not a
        // decade loop to Integer.MAX_VALUE
        if (!Double.isFinite(transformedMin) || !Double.isFinite(transformedMax)
                || transformedMax - transformedMin <= 0) {
            return new ArrayList<>();
        }

        int numTicks = Math.max(MIN_TARGET_TICKS, Math.min(10, viewport.getPlotHeight() / VALUE_AXIS_MIN_SPACING));
        YAxisScale yAxisScale = viewport.getYAxisScale();
        return switch (yAxisScale) {
            case LINEAR, SQRT -> evenTicks(transformedMin, transformedMax, numTicks, yAxisScale::inverseTransform);
            case LOG -> logTicks(transformedMin, transformedMax, numTicks, 0);
            case SYMLOG -> symlogTicks(transformedMin, transformedMax, numTicks, viewport.getPlotHeight());
        };
    }

    /**
     * Ticks at a nice interval (1, 2, 5 x 10^k) evenly spaced over [min, max], mapped to
     * data space by {@code toData}. Starts at the nice multiple at or below {@code min},
     * so the first tick may fall just off-plot; the drawing code clips it.
     */
    private List<Double> evenTicks(double min, double max, int numTicks, DoubleUnaryOperator toData) {
        List<Double> ticks = new ArrayList<>();
        double tickInterval = roundToNiceValueInterval((max - min) / (numTicks - 1));
        if (!(tickInterval > 0) || !Double.isFinite(tickInterval)) return ticks; // span below the doubles' floor
        double first = Math.floor(min / tickInterval) * tickInterval;

        // Counted, not accumulated: once the interval is under half an ulp of the value
        // (a view zoomed to [1, 1 + 2e-16]) `current += interval` never advances and an
        // accumulating loop hangs the EDT on every paint. Coincident ticks are harmless.
        int count = 1 + (int) Math.min(4L * numTicks, (long) Math.floor((max + tickInterval / 2 - first) / tickInterval));
        for (int i = 0; i < count; i++) {
            ticks.add(toData.applyAsDouble(first + i * tickInterval));
        }
        return ticks;
    }

    /**
     * Ticks for a LOG axis, at values a modeller reads as round: the densest round
     * placement that fits the tick budget, from every integer mantissa within a decade,
     * through 1-2-5 and whole decades, out to every 2, 5, 10... decades over a wide view.
     * One placement denser when the fitting one would leave fewer than two labels (a
     * short plot over a decade or so), and plain data-space steps once the view spans less
     * than a factor of about two, where those mantissas run out and log is near enough
     * linear that even spacing reads fine.
     *
     * @param transformedMin viewport minimum, in decades
     * @param transformedMax viewport maximum, in decades
     * @param numTicks target tick count for the plot height
     * @param decadeAnchor the decade the coarse steps count from, so a step of two decades
     *        still lands there: 0 for LOG (1, 100, 10^4), 1 for SYMLOG's log region
     *        (10, 1000, 10^5), which keeps the seam at 10 ticked whatever the zoom
     */
    private List<Double> logTicks(double transformedMin, double transformedMax, int numTicks, double decadeAnchor) {
        List<Double> denser = null;
        List<Double> ticks;
        for (int level = 0; ; level++) {
            List<Double> candidate = logTickCandidate(level, transformedMin, transformedMax, decadeAnchor);
            if (candidate.size() <= numTicks + 1) {
                ticks = candidate.size() < 2 && denser != null ? denser : candidate;
                break;
            }
            denser = candidate;
        }
        double decades = transformedMax - transformedMin;
        if (ticks.size() >= MIN_TARGET_TICKS || decades >= LOG_EVEN_STEPS_MAX_DECADES) return ticks;

        // Under a factor of ~2 end to end even 1..9 gives too few (9.5..19 holds only
        // 10): even data-space steps do better there, and log is near enough linear
        // that their spacing reads fine. Only there: over a wide view on a short plot the
        // steps would all crowd into the top decade, so a sparse round pair is kept. Keep
        // the round set too when the steps do no better, so a step never lands on 0.
        double minValue = Math.pow(10, transformedMin);
        double maxValue = Math.pow(10, transformedMax);
        List<Double> evenSteps = new ArrayList<>();
        for (double step : evenTicks(minValue, maxValue, numTicks, DoubleUnaryOperator.identity())) {
            // Judged in transformed space with the usual slack: pow(10, log10(3.2)) is
            // 3.2000000000000006, and an exact compare dropped a tick sitting on the edge
            if (inRange(Math.log10(step), transformedMin, transformedMax)) evenSteps.add(step);
        }
        return evenSteps.size() > ticks.size() ? evenSteps : ticks;
    }

    /**
     * The round-value placements for a LOG axis, densest first: the mantissa sets of
     * {@link #LOG_DECADE_SUBDIVISIONS}, then whole decades every 2, 5, 10, 20, 50...
     * Tick counts never increase with the level, so the first level within budget is the
     * densest that fits, and some level always fits since the coarse steps grow without
     * bound. No rung is more than 2.5x the one before, which bounds how far over budget
     * "one placement denser" can land.
     */
    private List<Double> logTickCandidate(int level, double transformedMin, double transformedMax, double decadeAnchor) {
        if (level < LOG_DECADE_SUBDIVISIONS.length) {
            return decadeTicks(transformedMin, transformedMax, LOG_DECADE_SUBDIVISIONS[level]);
        }
        int coarse = level - LOG_DECADE_SUBDIVISIONS.length;
        double step = COARSE_DECADE_STEPS[coarse % COARSE_DECADE_STEPS.length]
            * Math.pow(10, coarse / COARSE_DECADE_STEPS.length);
        return coarseDecadeTicks(transformedMin, transformedMax, step, decadeAnchor);
    }

    /** Every {@code 10^(anchor + k * step)} within [transformedMin, transformedMax], ascending. */
    private List<Double> coarseDecadeTicks(double transformedMin, double transformedMax, double step, double decadeAnchor) {
        List<Double> ticks = new ArrayList<>();
        long first = (long) Math.ceil((transformedMin - decadeAnchor - LOG_TICK_EPSILON) / step);
        long last = (long) Math.floor((transformedMax - decadeAnchor + LOG_TICK_EPSILON) / step);
        for (long k = first; k <= last; k++) {
            ticks.add(Math.pow(10, decadeAnchor + k * step));
        }
        return ticks;
    }

    /** Every {@code mantissa x 10^k} within [transformedMin, transformedMax], ascending. */
    private List<Double> decadeTicks(double transformedMin, double transformedMax, double[] mantissas) {
        List<Double> ticks = new ArrayList<>();
        int firstDecade = (int) Math.floor(transformedMin);
        int lastDecade = (int) Math.ceil(transformedMax);
        for (int decade = firstDecade; decade <= lastDecade; decade++) {
            double base = Math.pow(10, decade);
            for (double mantissa : mantissas) {
                if (inRange(decade + Math.log10(mantissa), transformedMin, transformedMax)) {
                    ticks.add(mantissa * base);
                }
            }
        }
        return ticks;
    }

    /**
     * Ticks for a SYMLOG axis: each log region gets LOG's round placement counted from the
     * seam, so +/-L is ticked whatever the zoom; the linear region between gets even
     * data-space steps; and the target count is split between the regions by the share of
     * the axis each occupies, so density stays comparable with the other scales. A region
     * too thin to hold a label is left unticked rather than given two labels on top of
     * each other -- unless that leaves the axis with too few labels altogether (a short
     * plot), when every region is ticked regardless.
     */
    private List<Double> symlogTicks(double transformedMin, double transformedMax, int numTicks, int plotHeight) {
        List<Double> ticks = symlogRegionTicks(transformedMin, transformedMax, numTicks, plotHeight, VALUE_AXIS_MIN_SPACING);
        if (ticks.size() < MIN_TARGET_TICKS) {
            ticks = symlogRegionTicks(transformedMin, transformedMax, numTicks, plotHeight, 0);
        }
        return ticks;
    }

    /**
     * The SYMLOG regions' ticks, skipping any region under {@code minRegionPixels} tall.
     * When the linear region is skipped the two seam ticks sit within a label of each
     * other, so they collapse to a single 0.
     */
    private List<Double> symlogRegionTicks(double transformedMin, double transformedMax, int numTicks,
                                           int plotHeight, int minRegionPixels) {
        YAxisScale scale = YAxisScale.SYMLOG;
        double threshold = scale.linearThreshold().orElseThrow();
        double seam = scale.transform(threshold);
        double span = transformedMax - transformedMin;
        double pixelsPerUnit = plotHeight / span;
        List<Double> ticks = new ArrayList<>();

        // The log regions, the negative one as the positive one's mirror image
        for (int sign : new int[] {1, -1}) {
            double lo = Math.max(seam, sign > 0 ? transformedMin : -transformedMax);
            double hi = sign > 0 ? transformedMax : -transformedMin;
            if ((hi - lo) * pixelsPerUnit >= minRegionPixels) {
                int budget = regionBudget(numTicks, (hi - lo) / span);
                for (double tick : logTicks(lo, hi, budget, seam)) ticks.add(sign * tick);
            }
        }

        // The linear region, in data space
        double linearLo = Math.max(-seam, transformedMin);
        double linearHi = Math.min(seam, transformedMax);
        boolean linearShown = (linearHi - linearLo) * pixelsPerUnit >= minRegionPixels;
        if (linearShown) {
            int budget = regionBudget(numTicks, (linearHi - linearLo) / span);
            double lo = scale.inverseTransform(linearLo);
            double hi = scale.inverseTransform(linearHi);
            for (double tick : evenTicks(lo, hi, budget, DoubleUnaryOperator.identity())) {
                if (inRange(scale.transform(tick), linearLo, linearHi)) ticks.add(tick);
            }
        }

        // The seam belongs to two regions. Snap it to exactly +/-L, so the grid can tell
        // the marker's row from a neighbour by value, then keep one copy. Only exact
        // duplicates go: a tolerance would eat neighbouring ticks on a view of tiny values.
        ticks.replaceAll(tick -> isThreshold(tick, threshold) ? Math.copySign(threshold, tick) : tick);
        if (!linearShown && ticks.contains(threshold) && ticks.contains(-threshold)) {
            ticks.removeIf(tick -> tick == threshold || tick == -threshold);
            ticks.add(0.0);
        }
        ticks.sort(null);
        List<Double> distinct = new ArrayList<>(ticks.size());
        for (double tick : ticks) {
            if (distinct.isEmpty() || distinct.get(distinct.size() - 1) != tick) distinct.add(tick);
        }
        return distinct;
    }

    /** A region's share of the tick budget, never below the two a nice interval needs. */
    private static int regionBudget(int numTicks, double share) {
        return Math.max(2, (int) Math.round(numTicks * share));
    }

    private static boolean inRange(double transformed, double transformedMin, double transformedMax) {
        return transformed >= transformedMin - LOG_TICK_EPSILON && transformed <= transformedMax + LOG_TICK_EPSILON;
    }

    /**
     * Whether {@code value} is the linear-region threshold, +L or -L, allowing the ulp of
     * drift an even step accumulates (9.6 + 8 x 0.05 is 10.000000000000002) and no more,
     * so a real tick a hair from the seam is never mistaken for it.
     */
    private static boolean isThreshold(double value, double threshold) {
        return Math.abs(Math.abs(value) - threshold) <= 4 * Math.ulp(threshold);
    }

    /**
     * Draws the grid lines aligned with axis ticks.
     *
     * @param g2d Graphics context
     * @param viewport Current viewport
     * @param axisInfo Pre-calculated axis information
     * @param colors The current theme's plot colours (resolved once per paint)
     */
    public void drawGrid(Graphics2D g2d, ViewPort viewport, AxisInfo axisInfo, PlotColors colors) {
        g2d.setColor(colors.grid);
        g2d.setStroke(new BasicStroke(GRID_STROKE_WIDTH));

        int plotX = viewport.getPlotX();
        int plotY = viewport.getPlotY();
        int plotWidth = viewport.getPlotWidth();
        int plotHeight = viewport.getPlotHeight();

        // Draw vertical grid lines aligned with time axis ticks
        for (Long tickTime : axisInfo.timeTicks) {
            int screenX = viewport.timeToScreenX(tickTime);
            if (screenX >= plotX && screenX <= plotX + plotWidth) {
                g2d.drawLine(screenX, plotY, screenX, plotY + plotHeight);
            }
        }

        // Draw horizontal grid lines aligned with value axis ticks. The tick at a scale's
        // threshold (+/-L) is the marker's, decided by value rather than by pixel row so
        // the dashed cue never sits on, or one pixel off, a solid line. Exact: the tick
        // placement snaps the seam tick to exactly +/-L.
        OptionalDouble threshold = viewport.getYAxisScale().linearThreshold();
        for (Double tickValue : axisInfo.valueTicks) {
            if (threshold.isPresent() && Math.abs(tickValue) == threshold.getAsDouble()) continue;
            drawHorizontalLine(g2d, viewport, viewport.valueToScreenY(tickValue));
        }
    }

    /** Draws a plot-wide horizontal line at {@code screenY} if it lies inside the plot area. */
    private void drawHorizontalLine(Graphics2D g2d, ViewPort viewport, int screenY) {
        int plotY = viewport.getPlotY();
        if (screenY >= plotY && screenY <= plotY + viewport.getPlotHeight()) {
            int plotX = viewport.getPlotX();
            g2d.drawLine(plotX, screenY, plotX + viewport.getPlotWidth(), screenY);
        }
    }

    /**
     * Marks where the scale changes behaviour: a dashed plot-wide line at +L and -L for a
     * scale with a linear region (SYMLOG), nothing for the rest. Drawn whether or not the
     * grid is, and in place of the grid line on its row (see {@link #drawGrid}): without
     * the cue 5 to 10 and 10 to 100 read as equal steps.
     *
     * @param g2d Graphics context
     * @param viewport Current viewport
     * @param colors The current theme's plot colours (resolved once per paint)
     */
    public void drawScaleThresholds(Graphics2D g2d, ViewPort viewport, PlotColors colors) {
        OptionalDouble threshold = viewport.getYAxisScale().linearThreshold();
        if (threshold.isEmpty()) return;

        // Derived from the grid role rather than a theme key of its own, so the marker keeps
        // the grid's relationship to the background in every theme while reading as deliberate.
        g2d.setColor(PlotColors.shiftForContrast(colors.grid, colors.background, THRESHOLD_CONTRAST_SHIFT));
        g2d.setStroke(THRESHOLD_STROKE);
        double linearThreshold = threshold.getAsDouble();
        drawHorizontalLine(g2d, viewport, viewport.valueToScreenY(linearThreshold));
        drawHorizontalLine(g2d, viewport, viewport.valueToScreenY(-linearThreshold));
    }

    /**
     * Draws both time and value axes with ticks, labels and titles.
     *
     * @param g2d Graphics context
     * @param viewport Current viewport
     * @param axisInfo Pre-calculated axis information
     * @param colors The current theme's plot colours (resolved once per paint)
     * @param xTitle The X axis' title
     * @param yTitle The left Y axis' title
     */
    public void drawAxes(Graphics2D g2d, ViewPort viewport, AxisInfo axisInfo, PlotColors colors,
                         String xTitle, String yTitle) {
        g2d.setStroke(new BasicStroke(AXIS_STROKE_WIDTH));
        g2d.setFont(LABEL_FONT);

        drawTimeAxis(g2d, viewport, axisInfo, colors);
        drawValueAxis(g2d, viewport, axisInfo, colors);
        drawAxisTitles(g2d, viewport, axisInfo, colors, xTitle, yTitle);
    }

    /**
     * Draws the right (y2) value axis: ticks on the plot's right edge, labels to their right,
     * and its title beyond them. No grid -- the grid follows the left axis.
     *
     * @param g2d Graphics context
     * @param y2View The right axis as a single-axis view ({@link ViewPort#forY2})
     * @param colors The current theme's plot colours (resolved once per paint)
     * @param y2Title The right axis' title
     * @param panelWidth The width of the panel drawn on, which the title is kept inside
     */
    public void drawRightValueAxis(Graphics2D g2d, ViewPort y2View, PlotColors colors,
                                   String y2Title, int panelWidth) {
        g2d.setStroke(new BasicStroke(AXIS_STROKE_WIDTH));
        g2d.setFont(LABEL_FONT);
        FontMetrics fm = g2d.getFontMetrics();

        int rightX = y2View.getPlotX() + y2View.getPlotWidth();
        int plotY = y2View.getPlotY();
        int plotHeight = y2View.getPlotHeight();
        List<Double> ticks = calculateValueTicks(y2View);
        int decimalPlaces = decimalPlacesForTicks(ticks);

        int maxLabelWidth = 0;
        for (Double tickValue : ticks) {
            int screenY = y2View.valueToScreenY(tickValue);
            if (screenY >= plotY && screenY <= plotY + plotHeight) {
                String valueLabel = formatValue(tickValue, decimalPlaces);
                maxLabelWidth = Math.max(maxLabelWidth, fm.stringWidth(valueLabel));
                g2d.setColor(colors.axis);
                g2d.drawLine(rightX, screenY, rightX + TICK_MARK_LENGTH, screenY);
                g2d.setColor(colors.label);
                g2d.drawString(valueLabel, rightX + VALUE_LABEL_OFFSET, screenY + fm.getAscent() / 2);
            }
        }

        // The right title's gap from its labels, on their far side; measured over the ticks drawn
        g2d.setFont(TITLE_FONT);
        FontMetrics titleFm = g2d.getFontMetrics();
        int baseline = rightX + VALUE_LABEL_OFFSET + maxLabelWidth + Y_TITLE_GAP
            - titleFm.getDescent() + titleFm.getAscent();
        baseline = Math.min(baseline, panelWidth - TITLE_EDGE_INSET - titleFm.getDescent());
        y2TitleBounds = drawValueAxisTitle(g2d, y2Title, baseline, plotY, plotHeight, colors);
    }

    /**
     * How far a value axis' tick labels and title reach out from the plot in {@code view}:
     * a margin at least this wide holds both on the panel without the title on the labels.
     *
     * @param metrics the metrics of a font on the surface painted on
     */
    public int valueAxisReach(ViewPort view, Function<Font, FontMetrics> metrics) {
        int widest = widestValueLabel(calculateValueTicks(view), metrics.apply(LABEL_FONT));
        return VALUE_LABEL_OFFSET + widest + Y_TITLE_GAP + metrics.apply(TITLE_FONT).getAscent() + TITLE_EDGE_INSET;
    }

    /** The widest label among {@code ticks}, every one measured whether drawn or not. */
    private int widestValueLabel(List<Double> ticks, FontMetrics labelFm) {
        int decimalPlaces = decimalPlacesForTicks(ticks);
        int widest = 0;
        for (Double tickValue : ticks) {
            widest = Math.max(widest, labelFm.stringWidth(formatValue(tickValue, decimalPlaces)));
        }
        return widest;
    }

    /** Where the X title was last drawn, padded for the pointer, or null when it was not. */
    public Rectangle xTitleBounds() {
        return xTitleBounds;
    }

    /** Where the left Y title was last drawn, padded for the pointer, or null when it was not. */
    public Rectangle yTitleBounds() {
        return yTitleBounds;
    }

    /** Where the right Y title was last drawn, padded for the pointer, or null when it was not. */
    public Rectangle y2TitleBounds() {
        return y2TitleBounds;
    }

    /** Forgets where the titles were: a paint without them must not leave old ones to hit. */
    public void clearTitleBounds() {
        xTitleBounds = null;
        yTitleBounds = null;
        y2TitleBounds = null;
    }

    /**
     * Draws the time axis with ticks and labels.
     */
    private void drawTimeAxis(Graphics2D g2d, ViewPort viewport, AxisInfo axisInfo, PlotColors colors) {
        int plotX = viewport.getPlotX();
        int plotY = viewport.getPlotY();
        int plotWidth = viewport.getPlotWidth();
        int plotHeight = viewport.getPlotHeight();

        FontMetrics fm = g2d.getFontMetrics();

        // Pre-compute decimal places for NUMERIC labels (consistent with Y-axis approach)
        if (viewport.getXAxisType() == XAxisType.NUMERIC && axisInfo.timeTicks.size() >= 2) {
            long scale = com.kalix.ide.flowviz.transform.PlotTypeTransformer.NUMERIC_SCALE;
            List<Double> decodedTicks = new ArrayList<>();
            for (Long tick : axisInfo.timeTicks) {
                decodedTicks.add((double) tick / scale);
            }
            numericDecimalPlaces = decimalPlacesForTicks(decodedTicks);
        }

        // Tick interval drives the label format for time axes (e.g. hourly ticks need
        // hour-of-day in the label; daily ticks don't). Falls back to the full range
        // when there's only one tick.
        long tickIntervalMs = axisInfo.timeTicks.size() >= 2
            ? axisInfo.timeTicks.get(1) - axisInfo.timeTicks.get(0)
            : axisInfo.timeRangeMs;

        for (Long tickTime : axisInfo.timeTicks) {
            int screenX = viewport.timeToScreenX(tickTime);

            if (screenX >= plotX && screenX <= plotX + plotWidth) {
                // Draw tick mark
                g2d.setColor(colors.axis);
                g2d.drawLine(screenX, plotY + plotHeight, screenX, plotY + plotHeight + TICK_MARK_LENGTH);

                // Draw label
                String timeLabel = formatXAxisLabel(tickTime, tickIntervalMs, viewport.getXAxisType());
                int labelWidth = fm.stringWidth(timeLabel);
                g2d.setColor(colors.label);
                g2d.drawString(timeLabel, screenX - labelWidth / 2,
                             plotY + plotHeight + TIME_LABEL_OFFSET);
            }
        }
    }

    /**
     * Draws the value axis with ticks and labels.
     */
    private void drawValueAxis(Graphics2D g2d, ViewPort viewport, AxisInfo axisInfo, PlotColors colors) {
        int plotX = viewport.getPlotX();
        int plotY = viewport.getPlotY();
        int plotHeight = viewport.getPlotHeight();

        FontMetrics fm = g2d.getFontMetrics();
        int decimalPlaces = decimalPlacesForTicks(axisInfo.valueTicks);

        for (Double tickValue : axisInfo.valueTicks) {
            int screenY = viewport.valueToScreenY(tickValue);

            if (screenY >= plotY && screenY <= plotY + plotHeight) {
                // Draw tick mark
                g2d.setColor(colors.axis);
                g2d.drawLine(plotX - TICK_MARK_LENGTH, screenY, plotX, screenY);

                // Draw label
                String valueLabel = formatValue(tickValue, decimalPlaces);
                int labelHeight = fm.getAscent();
                g2d.setColor(colors.label);
                g2d.drawString(valueLabel, plotX - VALUE_LABEL_OFFSET - fm.stringWidth(valueLabel),
                             screenY + labelHeight / 2);
            }
        }
    }

    /**
     * Rounds a value interval to a nice, human-readable number.
     */
    private double roundToNiceValueInterval(double interval) {
        double magnitude = Math.pow(10, Math.floor(Math.log10(interval)));
        double normalizedInterval = interval / magnitude;

        if (normalizedInterval <= 1) return magnitude;
        if (normalizedInterval <= 2) return 2 * magnitude;
        if (normalizedInterval <= 5) return 5 * magnitude;
        return 10 * magnitude;
    }

    /**
     * Formats an X-axis label based on axis type.
     */
    private String formatXAxisLabel(long value, long tickIntervalMs, XAxisType xAxisType) {
        if (xAxisType == XAxisType.PERCENTILE) {
            return formatPercentile(value);
        } else if (xAxisType == XAxisType.COUNT) {
            return formatCount(value);
        } else if (xAxisType == XAxisType.NUMERIC) {
            return formatNumeric(value);
        } else {
            return TimeFormatUtil.formatForTickInterval(value, tickIntervalMs);
        }
    }

    /**
     * Formats a fake timestamp as a percentile label.
     */
    private String formatPercentile(long fakeTimestamp) {
        double percentile = (double) fakeTimestamp / PERCENTILE_SCALE;

        // Format with appropriate precision
        if (percentile == Math.floor(percentile)) {
            return String.format("%.0f%%", percentile);
        } else {
            return String.format("%.1f%%", percentile);
        }
    }

    /**
     * Formats a count value for axis labels.
     */
    private String formatCount(long count) {
        // Use thousands separator for large numbers
        if (count >= 1000) {
            return String.format("%,d", count);
        } else {
            return String.format("%d", count);
        }
    }

    /**
     * Formats a fake timestamp as a numeric value label.
     * Decodes from NUMERIC_SCALE encoding and formats consistently with Y-axis labels.
     */
    private String formatNumeric(long fakeTimestamp) {
        double value = (double) fakeTimestamp / com.kalix.ide.flowviz.transform.PlotTypeTransformer.NUMERIC_SCALE;
        return formatValue(value, numericDecimalPlaces);
    }

    /**
     * Calculates the number of decimal places needed to distinguish tick labels,
     * based on the spacing between consecutive ticks.
     */
    private int decimalPlacesForTicks(List<Double> ticks) {
        if (ticks.size() < 2) return 9;

        double minSpacing = Double.MAX_VALUE;
        for (int i = 1; i < ticks.size(); i++) {
            double spacing = Math.abs(ticks.get(i) - ticks.get(i - 1));
            if (spacing > 0) {
                minSpacing = Math.min(minSpacing, spacing);
            }
        }

        if (minSpacing == Double.MAX_VALUE) return 9;

        // Enough decimal places for 2 significant figures of the tick interval
        int places = (int) Math.ceil(-Math.log10(minSpacing)) + 2;
        return Math.max(0, Math.min(places, 9));
    }

    /**
     * Formats a value for axis labels with the given number of decimal places.
     */
    private String formatValue(double value, int decimalPlaces) {
        String formatted = String.format("%." + decimalPlaces + "f", value);
        if (formatted.contains(".")) {
            formatted = formatted.replaceAll("0*$", "").replaceAll("\\.$", "");
        }
        return formatted;
    }

    /**
     * Draws the titles of the time axis and the left value axis, and records where they are.
     */
    private void drawAxisTitles(Graphics2D g2d, ViewPort viewport, AxisInfo axisInfo, PlotColors colors,
                                String xTitle, String yTitle) {
        g2d.setColor(colors.label);
        g2d.setFont(TITLE_FONT);
        FontMetrics titleFm = g2d.getFontMetrics();

        int plotX = viewport.getPlotX();
        int plotY = viewport.getPlotY();
        int plotWidth = viewport.getPlotWidth();
        int plotHeight = viewport.getPlotHeight();

        int xTitleWidth = titleFm.stringWidth(xTitle);
        int xTitleX = plotX + (plotWidth - xTitleWidth) / 2;
        int xTitleY = plotY + plotHeight + TIME_TITLE_OFFSET;
        g2d.drawString(xTitle, xTitleX, xTitleY);
        xTitleBounds = padded(new Rectangle(xTitleX, xTitleY - titleFm.getAscent(),
            xTitleWidth, titleFm.getAscent() + titleFm.getDescent()));

        // Calculate dynamic Y-axis title offset based on maximum label width
        g2d.setFont(LABEL_FONT);
        int maxLabelWidth = widestValueLabel(axisInfo.valueTicks, g2d.getFontMetrics());

        // Dynamic offset: base spacing + max label width + small padding; never so far
        // that the title leaves the panel
        int dynamicOffset = VALUE_LABEL_OFFSET + maxLabelWidth + Y_TITLE_GAP;
        g2d.setFont(TITLE_FONT);
        int baseline = Math.max(plotX - dynamicOffset, TITLE_EDGE_INSET + titleFm.getAscent());
        yTitleBounds = drawValueAxisTitle(g2d, yTitle, baseline, plotY, plotHeight, colors);
    }

    /**
     * Draws a value axis' title turned to read upwards, centred on the plot's height, with
     * its baseline at {@code baselineX}, and returns where it landed on the panel. The
     * bounds are worked out from the font metrics, not read back through the rotated
     * transform, so they stay in the panel's coordinates whatever scale the screen paints at.
     */
    private static Rectangle drawValueAxisTitle(Graphics2D g2d, String title, int baselineX,
                                                int plotY, int plotHeight, PlotColors colors) {
        FontMetrics titleFm = g2d.getFontMetrics();
        int titleWidth = titleFm.stringWidth(title);
        // Turned -90 degrees, the text runs up the screen from its start, and the glyphs
        // rise to the left of the baseline
        int bottom = plotY + (plotHeight + titleWidth) / 2;
        Graphics2D rotated = (Graphics2D) g2d.create();
        rotated.setColor(colors.label);
        rotated.rotate(-Math.PI / 2);
        rotated.drawString(title, -bottom, baselineX);
        rotated.dispose();
        return padded(new Rectangle(baselineX - titleFm.getAscent(), bottom - titleWidth,
            titleFm.getAscent() + titleFm.getDescent(), titleWidth));
    }

    /** {@code bounds} grown on every side, so the pointer need not land on a glyph. */
    private static Rectangle padded(Rectangle bounds) {
        bounds.grow(TITLE_HIT_PADDING, TITLE_HIT_PADDING);
        return bounds;
    }
}