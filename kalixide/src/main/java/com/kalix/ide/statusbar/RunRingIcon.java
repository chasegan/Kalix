package com.kalix.ide.statusbar;

import com.kalix.ide.runs.Run;
import com.kalix.ide.runs.RunState;
import com.kalix.ide.themes.StatusColors;

import javax.swing.Icon;
import javax.swing.UIManager;
import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Component;
import java.awt.Graphics;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.awt.geom.Arc2D;
import java.awt.geom.Ellipse2D;
import java.awt.geom.Path2D;
import java.awt.geom.Rectangle2D;

/**
 * A run as a ring. The ring fills clockwise from the top as the simulation progresses,
 * and its colour is the run's state, in the colours the Run Manager's tree uses
 * ({@link StatusColors}). A done run is a full ring with a tick, a failed run a full ring
 * with a cross, and a stopped run a ring left where it stopped, with a square.
 *
 * <p>The icon reads the run and the theme each time it paints, so one icon follows its
 * run and a theme switch with no rebuild.</p>
 */
public final class RunRingIcon implements Icon {

    /** The arc that shows a run starting or loading, which has no progress to show yet. */
    private static final double STARTING_ARC_DEGREES = 60;
    /** The least arc drawn for a running simulation, so a run at 0% is seen to be running. */
    private static final double LEAST_ARC_DEGREES = 12;

    private final Run run;
    private final int size;

    public RunRingIcon(Run run, int size) {
        this.run = run;
        this.size = size;
    }

    @Override
    public int getIconWidth() {
        return size;
    }

    @Override
    public int getIconHeight() {
        return size;
    }

    /** The colour of a run in {@code state}. */
    public static Color colorFor(RunState state) {
        return switch (state) {
            case LAUNCHING, LOADING -> StatusColors.yellow();
            case RUNNING -> StatusColors.blue();
            case DONE -> StatusColors.green();
            case FAILED -> StatusColors.red();
            case STOPPED -> StatusColors.muted();
        };
    }

    @Override
    public void paintIcon(Component c, Graphics g, int x, int y) {
        Graphics2D g2 = (Graphics2D) g.create();
        try {
            g2.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            g2.setRenderingHint(RenderingHints.KEY_STROKE_CONTROL, RenderingHints.VALUE_STROKE_PURE);
            float stroke = Math.max(2f, size / 7f);
            double inset = stroke / 2.0;
            double diameter = size - stroke;
            double left = x + inset;
            double top = y + inset;

            RunState state = run.state();
            Color color = colorFor(state);
            g2.setStroke(new BasicStroke(stroke, BasicStroke.CAP_BUTT, BasicStroke.JOIN_ROUND));

            double filled = switch (state) {
                case LAUNCHING, LOADING -> STARTING_ARC_DEGREES;
                case RUNNING -> Math.max(LEAST_ARC_DEGREES, run.progress() * 360);
                case STOPPED -> run.progress() * 360;
                case DONE, FAILED -> 360;
            };

            if (filled < 360) {
                g2.setColor(trackColor());
                g2.draw(new Ellipse2D.Double(left, top, diameter, diameter));
            }
            g2.setColor(color);
            if (filled >= 360) {
                g2.draw(new Ellipse2D.Double(left, top, diameter, diameter));
            } else if (filled > 0) {
                // Java's angles run anticlockwise from three o'clock.
                g2.draw(new Arc2D.Double(left, top, diameter, diameter, 90, -filled, Arc2D.OPEN));
            }

            if (state == RunState.DONE || state == RunState.FAILED) {
                g2.setStroke(new BasicStroke(Math.max(1.5f, size / 9f),
                    BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
                g2.draw(state == RunState.DONE ? tick(x, y) : cross(x, y));
            } else if (state == RunState.STOPPED) {
                // The muted arc alone can read as the track; the square says stopped.
                double side = size * 0.26;
                g2.fill(new Rectangle2D.Double(x + (size - side) / 2, y + (size - side) / 2, side, side));
            }
        } finally {
            g2.dispose();
        }
    }

    /** The unfilled part of the ring: the theme's border colour. */
    private static Color trackColor() {
        Color c = UIManager.getColor("Component.borderColor");
        return c != null ? c : new Color(200, 200, 200);
    }

    private Path2D tick(int x, int y) {
        Path2D path = new Path2D.Double();
        path.moveTo(x + size * 0.31, y + size * 0.52);
        path.lineTo(x + size * 0.45, y + size * 0.66);
        path.lineTo(x + size * 0.70, y + size * 0.37);
        return path;
    }

    private Path2D cross(int x, int y) {
        Path2D path = new Path2D.Double();
        path.moveTo(x + size * 0.36, y + size * 0.36);
        path.lineTo(x + size * 0.64, y + size * 0.64);
        path.moveTo(x + size * 0.64, y + size * 0.36);
        path.lineTo(x + size * 0.36, y + size * 0.64);
        return path;
    }
}
