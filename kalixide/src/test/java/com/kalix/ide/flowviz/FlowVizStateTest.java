package com.kalix.ide.flowviz;

import com.kalix.ide.flowviz.data.DatasetSeries;
import com.kalix.ide.flowviz.rendering.LineShape;
import com.kalix.ide.flowviz.stats.MaskMode;
import com.kalix.ide.flowviz.stats.SeasonalMaskMode;
import com.kalix.ide.flowviz.transform.AggregationMethod;
import com.kalix.ide.flowviz.transform.AggregationPeriod;
import com.kalix.ide.flowviz.transform.PlotType;
import com.kalix.ide.flowviz.transform.YAxisScale;

import org.junit.jupiter.api.Test;

import java.time.Month;
import java.util.List;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Pins what the state guarantees by construction about the secondary Y axis: its series
 * are a subset of the visible series, so a series that leaves the plot leaves the axis and
 * a ref not visible cannot be put there; and two states with no secondary axis are equal
 * through its NaN range, which history dedup relies on.
 */
class FlowVizStateTest {

    private static final DatasetSeries A = new DatasetSeries("/tmp/x.csv", "a");
    private static final DatasetSeries B = new DatasetSeries("/tmp/x.csv", "b");

    @Test
    void theRightAxisSeriesAreASubsetOfTheVisibleSeries() {
        FlowVizState both = FlowVizState.INITIAL.withVisibleSeries(List.of(A, B))
            .withSeriesOnRightAxis(A, true).withSeriesOnRightAxis(B, true);
        assertEquals(Set.of(A, B), both.getRightAxisSeries());
        assertTrue(both.isRightAxisInUse());

        FlowVizState narrowed = both.withVisibleSeries(List.of(A));
        assertEquals(Set.of(A), narrowed.getRightAxisSeries(), "a series that leaves the plot leaves the right axis");

        FlowVizState empty = narrowed.withVisibleSeries(List.of());
        assertFalse(empty.isRightAxisInUse());
        assertFalse(empty.withVisibleSeries(List.of(A, B)).isOnRightAxis(A), "and comes back on the left");
    }

    @Test
    void movingASeriesThatIsNotVisibleChangesNothing() {
        FlowVizState s = FlowVizState.INITIAL.withVisibleSeries(List.of(A));
        assertEquals(s, s.withSeriesOnRightAxis(B, true));
    }

    @Test
    void aRightAxisIsBornAutoRangedAndItsFlagGoesWithIt() {
        FlowVizState manual = FlowVizState.INITIAL.withVisibleSeries(List.of(A, B)).withAutoRangeAll(false);
        assertFalse(manual.isAutoRange(Axis.Y));
        assertTrue(manual.isAutoRange(Axis.Y2), "no right axis: the flag waits, true, for the next one");

        FlowVizState split = manual.withSeriesOnRightAxis(A, true);
        assertTrue(split.isAutoRange(Axis.Y2), "born auto-ranged, whatever the left axis is");
        assertFalse(split.isAutoRange(Axis.Y));
        assertTrue(split.isAutoRangeAny());
        assertFalse(split.isAutoRangeAll());

        FlowVizState pinned = split.withAutoRange(Axis.Y2, false);
        assertFalse(pinned.isAutoRange(Axis.Y2));
        assertFalse(pinned.isAutoRangeAny(), "neither axis follows the data now");

        FlowVizState rejoined = pinned.withSeriesOnRightAxis(A, false);
        assertEquals(manual, rejoined, "the right axis' flag goes with the axis, so the states compare equal");
    }

    @Test
    void withAutoRangeAllSetsEveryAxis() {
        FlowVizState s = FlowVizState.INITIAL.withVisibleSeries(List.of(A, B)).withSeriesOnRightAxis(A, true)
            .withAutoRange(Axis.Y2, false);
        assertTrue(s.withAutoRangeAll(true).isAutoRangeAll());
        assertFalse(s.withAutoRangeAll(false).isAutoRangeAny());
    }

    @Test
    void theTimeAxisHasNoAutoRangeFlag() {
        FlowVizState s = FlowVizState.INITIAL;
        assertThrows(IllegalArgumentException.class, () -> s.isAutoRange(Axis.X));
        assertThrows(IllegalArgumentException.class, () -> s.withAutoRange(Axis.X, true));
    }

    @Test
    void statesWithNoRightAxisAreEqualThroughItsNaNRange() {
        FlowVizState s = FlowVizState.INITIAL.withVisibleSeries(List.of(A));
        assertTrue(Double.isNaN(s.getY2MinValue()));
        assertEquals(s, s.withViewport(null), "NaN compares equal to NaN here, or no entry could ever dedup");
        assertEquals(s.hashCode(), s.withViewport(null).hashCode());
    }

    @Test
    void everyChangeKeepsTheAxisTitles() {
        AxisTitles titles = AxisTitles.NONE.with(Axis.X, "Water year").with(Axis.Y2, "Storage");
        FlowVizState s = FlowVizState.INITIAL.withVisibleSeries(List.of(A, B)).withAxisTitles(titles);
        List<FlowVizState> changed = List.of(
            s.withVisibleSeries(List.of(A)),
            s.withCheckedSources(Set.of()),
            s.withAggregation(AggregationPeriod.DAILY, AggregationMethod.MEAN),
            s.withPlotType(PlotType.CUMULATIVE),
            s.withYAxisScale(YAxisScale.LOG),
            s.withLineShape(LineShape.STEPPED),
            s.withMaskMode(MaskMode.EACH),
            s.withSeasonalMaskMode(SeasonalMaskMode.DISABLED),
            s.withAutoRange(Axis.Y, false),
            s.withAutoRangeAll(false),
            s.withSeriesOnRightAxis(A, true),
            s.withViewport(null));
        for (FlowVizState c : changed) {
            assertEquals(titles, c.getAxisTitles());
        }
    }

    /** A plot type that changes what X holds drops the X title; the Y titles stay either way. */
    @Test
    void aPlotTypeChangeKeepsTheXTitleOnlyWhileXHoldsTheSame() {
        AxisTitles titles = AxisTitles.NONE.with(Axis.X, "Water year").with(Axis.Y, "Flow").with(Axis.Y2, "Storage");
        FlowVizState s = FlowVizState.INITIAL.withAxisTitles(titles);

        assertEquals(titles, s.withPlotType(PlotType.CUMULATIVE).getAxisTitles(), "X still time");

        for (PlotType type : List.of(PlotType.EXCEEDANCE, PlotType.DOUBLE_MASS)) {
            AxisTitles after = s.withPlotType(type).getAxisTitles();
            assertEquals(titles.with(Axis.X, null), after, type.name());
        }
        FlowVizState exceedance = FlowVizState.INITIAL.withPlotType(PlotType.EXCEEDANCE)
            .withAxisTitles(AxisTitles.NONE.with(Axis.X, "Probability"));
        assertEquals(AxisTitles.NONE, exceedance.withPlotType(PlotType.VALUES).getAxisTitles(), "and back to time");
    }

    @Test
    void aTitleChangeIsAChangeOfWhatThePlotDraws() {
        FlowVizState s = FlowVizState.INITIAL.withVisibleSeries(List.of(A));
        FlowVizState titled = s.withAxisTitles(AxisTitles.NONE.with(Axis.Y, "Flow"));
        assertNotEquals(s, titled);
        assertNotEquals(s.hashCode(), titled.hashCode());
        assertTrue(titled.differsInPlotFrom(s), "or a rename would not repaint");
        assertEquals(s, titled.withAxisTitles(AxisTitles.NONE));
    }

    @Test
    void aNewTabStartsOnTheDefaultTitles() {
        assertEquals(AxisTitles.NONE, FlowVizState.INITIAL.getAxisTitles());
        assertEquals(AxisTitles.NONE, FlowVizState.defaults().getAxisTitles());
    }

    /** A right-axis title is the user's: moving the last series back does not drop it. */
    @Test
    void aRightAxisTitleOutlivesTheRightAxis() {
        FlowVizState s = FlowVizState.INITIAL.withVisibleSeries(List.of(A)).withSeriesOnRightAxis(A, true)
            .withAxisTitles(AxisTitles.NONE.with(Axis.Y2, "Storage"));
        FlowVizState back = s.withSeriesOnRightAxis(A, false);
        assertFalse(back.isRightAxisInUse());
        assertEquals("Storage", back.getAxisTitles().custom(Axis.Y2));
    }

    private static final FlowVizState BASE = FlowVizState.INITIAL.withVisibleSeries(List.of(A, B));
    private static final SeasonalMaskMode SUMMER = SeasonalMaskMode.of(Set.of(Month.DECEMBER, Month.JANUARY));

    /** The Data page shows the display set, so it refreshes on exactly what that set is built from. */
    @Test
    void theDataViewChangesWithTheDisplaySetOnly() {
        for (FlowVizState changed : List.of(
                BASE.withVisibleSeries(List.of(A)),
                BASE.withAggregation(AggregationPeriod.DAILY, AggregationMethod.SUM),
                BASE.withAggregation(AggregationPeriod.ORIGINAL, AggregationMethod.MEAN),
                BASE.withPlotType(PlotType.CUMULATIVE),
                BASE.withMaskMode(MaskMode.EACH),
                BASE.withSeasonalMaskMode(SUMMER))) {
            assertTrue(FlowVizModel.displayDiffers(BASE, changed), changed.toString());
        }
        for (FlowVizState same : List.of(
                BASE.withAxisTitles(AxisTitles.NONE.with(Axis.Y, "Flow")),
                BASE.withYAxisScale(YAxisScale.LOG),
                BASE.withLineShape(LineShape.STEPPED),
                BASE.withAutoRangeAll(false),
                BASE.withSeriesOnRightAxis(A, true))) {
            assertFalse(FlowVizModel.displayDiffers(BASE, same), same.toString());
        }
    }

    /** The Stats page computes from the values, so the plot type and the drawing settings leave it be. */
    @Test
    void theStatsChangeWithTheirInputsOnly() {
        for (FlowVizState changed : List.of(
                BASE.withVisibleSeries(List.of(A)),
                BASE.withAggregation(AggregationPeriod.DAILY, AggregationMethod.SUM),
                BASE.withAggregation(AggregationPeriod.ORIGINAL, AggregationMethod.MEAN),
                BASE.withMaskMode(MaskMode.EACH),
                BASE.withSeasonalMaskMode(SUMMER))) {
            assertTrue(BASE.differsInStatsFrom(changed), changed.toString());
        }
        for (FlowVizState same : List.of(
                BASE.withPlotType(PlotType.CUMULATIVE),
                BASE.withAxisTitles(AxisTitles.NONE.with(Axis.Y, "Flow")),
                BASE.withYAxisScale(YAxisScale.LOG),
                BASE.withLineShape(LineShape.STEPPED),
                BASE.withSeriesOnRightAxis(A, true))) {
            assertFalse(BASE.differsInStatsFrom(same), same.toString());
        }
    }
}
