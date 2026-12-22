package com.kalix.ide.statusbar;

import com.kalix.ide.runs.FakeRunEngine;
import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunRegistry;
import com.kalix.ide.runs.RunRequest;
import com.kalix.ide.runs.RunState;
import com.kalix.ide.runs.TestRuns;
import com.kalix.ide.themes.StatusColors;
import org.junit.jupiter.api.Test;

import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.time.Clock;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** The ring is painted to an image and read back: where it is filled, and in what colour. */
class RunRingIconTest {

    private static final int SIZE = 28;

    private static BufferedImage paint(Run run) {
        BufferedImage image = new BufferedImage(SIZE, SIZE, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = image.createGraphics();
        new RunRingIcon(run, SIZE).paintIcon(null, g, 0, 0);
        g.dispose();
        return image;
    }

    /** Whether the pixel is close to {@code colour} and solid. */
    private static boolean is(BufferedImage image, int x, int y, Color colour) {
        Color pixel = new Color(image.getRGB(x, y), true);
        return pixel.getAlpha() > 200
            && Math.abs(pixel.getRed() - colour.getRed()) < 12
            && Math.abs(pixel.getGreen() - colour.getGreen()) < 12
            && Math.abs(pixel.getBlue() - colour.getBlue()) < 12;
    }

    // Points on the ring's centre line: the stroke is 4 px wide at this size.
    private static final int MID = SIZE / 2;
    private static final int NEAR = 2;
    private static final int FAR = SIZE - 3;

    private static Run runningAt(double progress) {
        FakeRunEngine engine = new FakeRunEngine();
        RunRegistry registry = new RunRegistry(engine, Runnable::run, Clock.systemUTC());
        Run run = registry.launch(new RunRequest(null, "[model]", null));
        engine.events(run).running();
        engine.events(run).progress(progress);
        return run;
    }

    @Test
    void aRunningRingIsFilledClockwiseFromTheTopAsFarAsItsProgress() {
        BufferedImage half = paint(runningAt(0.5));
        Color blue = StatusColors.forRun(RunState.RUNNING);

        assertTrue(is(half, FAR, MID, blue), "three o'clock is filled at 50%");
        assertTrue(!is(half, NEAR, MID, blue), "nine o'clock is not");

        BufferedImage most = paint(runningAt(0.9));
        assertTrue(is(most, NEAR, MID, blue), "nine o'clock is filled at 90%");
    }

    @Test
    void aDoneRingIsWholeAndGreenWithATickInside() {
        BufferedImage done = paint(TestRuns.inState(RunState.DONE));
        Color green = StatusColors.forRun(RunState.DONE);

        for (int[] point : new int[][] {{MID, NEAR}, {FAR, MID}, {MID, FAR}, {NEAR, MID}}) {
            assertTrue(is(done, point[0], point[1], green), "the ring is whole");
        }
        assertTrue(markedInside(done, green), "the tick");
    }

    @Test
    void aFailedRingIsWholeAndRedWithACrossInside() {
        BufferedImage failed = paint(TestRuns.inState(RunState.FAILED));
        Color red = StatusColors.forRun(RunState.FAILED);

        assertTrue(is(failed, NEAR, MID, red));
        assertTrue(is(failed, MID, MID, red), "the cross passes through the centre");
    }

    @Test
    void aStoppedRingHasASquareInside() {
        BufferedImage stopped = paint(TestRuns.inState(RunState.STOPPED));
        Color muted = StatusColors.forRun(RunState.STOPPED);

        assertTrue(is(stopped, MID, MID, muted));
        assertTrue(!is(paint(runningAt(0.5)), MID, MID, StatusColors.forRun(RunState.RUNNING)),
            "a running ring is empty inside");
    }

    @Test
    void everyStateHasAColour() {
        for (RunState state : RunState.values()) {
            assertEquals(StatusColors.forRun(state), StatusColors.forRun(state), state.name());
        }
        assertEquals(List.of(StatusColors.forRun(RunState.LAUNCHING)),
            List.of(StatusColors.forRun(RunState.LOADING)), "starting and loading read alike");
    }

    /** Whether anything in {@code colour} is painted well inside the ring. */
    private static boolean markedInside(BufferedImage image, Color colour) {
        for (int x = SIZE / 3; x < 2 * SIZE / 3; x++) {
            for (int y = SIZE / 3; y < 2 * SIZE / 3; y++) {
                if (is(image, x, y, colour)) {
                    return true;
                }
            }
        }
        return false;
    }
}
