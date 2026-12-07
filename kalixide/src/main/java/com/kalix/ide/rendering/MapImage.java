package com.kalix.ide.rendering;

import java.awt.AlphaComposite;
import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.Rectangle;
import java.awt.RenderingHints;
import java.awt.geom.Rectangle2D;
import java.awt.image.BufferedImage;
import java.awt.image.DataBufferInt;

/**
 * Draws a whole node diagram to an image, however much of it the map shows (#550).
 *
 * <p>The extent is measured, not worked out: the diagram is drawn once on a transparent
 * image and the extent is the box of the pixels that were painted. So this class knows
 * nothing of nodes, labels or anything else a diagram holds, and whatever the map's
 * renderer draws is inside the image.
 */
public final class MapImage {

    /**
     * Image pixels per map pixel, for a diagram that fits at it. Two is what a high-density
     * screen shows, and prints well. A diagram too large for it is drawn at one.
     */
    public static final int SCALE = 2;

    /**
     * Map pixels to the inch, for placing an image on a page: the density Windows and the
     * web give a screen pixel.
     */
    private static final int MAP_PIXELS_PER_INCH = 96;

    /** Clear space around the diagram, in map pixels. */
    static final int MARGIN = 16;

    /** The most pixels an image may hold. At four bytes each this is 256 MB. */
    static final long MAX_PIXELS = 64_000_000L;

    /** The most pixels a search for the drawing may cover. */
    private static final long SEARCH_PIXELS = 4 * MAX_PIXELS;

    /** The most pixels of a search held at once. */
    private static final long STRIP_PIXELS = 8_000_000L;

    /**
     * How far beyond the anchors drawing is first searched for on each side, in map
     * pixels. It covers a node's shape and a label of ordinary length, so most diagrams
     * are measured in one pass.
     */
    private static final int FIRST_REACH = 256;

    /** How many passes are made, doubling the reach, before the drawing found so far is taken. */
    private static final int MAX_PASSES = 6;

    private MapImage() {
    }

    /** Draws a diagram, without its background, for a view that is a size and a pan. */
    @FunctionalInterface
    public interface Painter {
        /**
         * @param g         where to draw, in map pixels
         * @param width     width of the view
         * @param height    height of the view
         * @param panX      where world x = 0 falls in the view
         * @param panY      where world y = 0 falls in the view
         * @param gridlines whether gridlines may be drawn; false while measuring, since
         *                  they have no extent
         */
        void paint(Graphics2D g, int width, int height, double panX, double panY, boolean gridlines);
    }

    /**
     * A diagram as drawn.
     *
     * @param image the image
     * @param scale image pixels per map pixel: {@link #SCALE}, or one for a large diagram
     */
    public record Drawn(BufferedImage image, int scale) {

        /** Image pixels to the inch at which the image is the size the map draws the diagram. */
        public int pixelsPerInch() {
            return MAP_PIXELS_PER_INCH * scale;
        }
    }

    /** The diagram is larger than an image may be at the zoom it was asked for at. */
    public static final class TooLargeException extends Exception {
        private static final long serialVersionUID = 1L;

        TooLargeException() {
            super("The diagram is too large to draw at this zoom.");
        }
    }

    /**
     * Draws the whole diagram on the given background, at {@link #SCALE} image pixels to
     * the map pixel, or at one where that would hold more than {@link #MAX_PIXELS}.
     *
     * @param anchors    a box holding every node's centre, in map pixels at a pan of zero
     *                   (world coordinates times the zoom); only where to look for drawing
     * @param background the colour behind the diagram
     * @param painter    draws the diagram
     * @return the diagram as drawn, or null when the painter draws nothing
     * @throws TooLargeException when the image would hold more than {@link #MAX_PIXELS}
     *                           even at one image pixel to the map pixel
     */
    public static Drawn render(Rectangle2D anchors, Color background, Painter painter)
            throws TooLargeException {
        Measured measured = measure(anchors, painter);
        if (measured == null) {
            return null;
        }
        int width = measured.painted.width + 2 * MARGIN;
        int height = measured.painted.height + 2 * MARGIN;
        int scale = fits((long) width * SCALE, (long) height * SCALE) ? SCALE : 1;
        requireFits(width, height);

        // The pan differs from the measuring pass by whole pixels, so every shape lands
        // where it was measured.
        double panX = measured.panX - measured.painted.x + MARGIN;
        double panY = measured.panY - measured.painted.y + MARGIN;

        BufferedImage image = new BufferedImage(width * scale, height * scale, BufferedImage.TYPE_INT_RGB);
        Graphics2D g = image.createGraphics();
        try {
            g.setColor(background);
            g.fillRect(0, 0, image.getWidth(), image.getHeight());
            g.scale(scale, scale);
            applyHints(g);
            painter.paint(g, width, height, panX, panY, true);
        } finally {
            g.dispose();
        }
        return new Drawn(image, scale);
    }

    /** Where the diagram's drawing fell in a measuring pass, and the pan of that pass. */
    private record Measured(Rectangle painted, double panX, double panY) {
    }

    /**
     * Finds the box of everything the painter draws, widening the search until the
     * drawing stops short of every edge. Null when nothing is drawn.
     *
     * <p>The search follows drawing outwards from the anchors, so it finds a label however
     * long. It does not find drawing that stands alone beyond the reach, with nothing
     * between it and the anchors. A diagram draws nothing like that: all of it is at or
     * between its nodes.
     */
    private static Measured measure(Rectangle2D anchors, Painter painter) throws TooLargeException {
        // Checked before any arithmetic on them: at a high zoom the anchors alone are
        // wider than a long can add to.
        if (!(anchors.getWidth() <= MAX_PIXELS && anchors.getHeight() <= MAX_PIXELS)) {
            throw new TooLargeException();
        }
        long reach = FIRST_REACH;
        for (int pass = 1; ; pass++) {
            long width = (long) Math.ceil(anchors.getWidth()) + 2 * reach;
            long height = (long) Math.ceil(anchors.getHeight()) + 2 * reach;
            // The search is wider than the image it leads to, and is held a strip at a
            // time, so it is allowed more than an image is. The image is checked when
            // its own size is known.
            if (width > MAX_PIXELS || width * height > SEARCH_PIXELS) {
                throw new TooLargeException();
            }
            double panX = reach - Math.floor(anchors.getX());
            double panY = reach - Math.floor(anchors.getY());

            Rectangle painted = paintedBounds((int) width, (int) height, panX, panY, painter);
            if (painted == null) {
                return null;
            }
            boolean cut = painted.x == 0 || painted.y == 0
                    || painted.x + painted.width == width || painted.y + painted.height == height;
            if (!cut || pass == MAX_PASSES) {
                return new Measured(painted, panX, panY);
            }
            reach *= 2;
        }
    }

    /**
     * The box of what the painter draws in a view of the given size, or null if it draws
     * nothing. The view is drawn a strip at a time on one transparent image, so a wide
     * search costs time and not memory.
     */
    private static Rectangle paintedBounds(int width, int height, double panX, double panY, Painter painter) {
        int stripHeight = (int) Math.max(1, Math.min(height, STRIP_PIXELS / width));
        BufferedImage strip = new BufferedImage(width, stripHeight, BufferedImage.TYPE_INT_ARGB);
        Rectangle all = null;
        for (int y = 0; y < height; y += stripHeight) {
            Graphics2D g = strip.createGraphics();
            try {
                g.setComposite(AlphaComposite.Clear);
                g.fillRect(0, 0, width, stripHeight);
                g.setComposite(AlphaComposite.SrcOver);
                g.translate(0, -y);
                applyHints(g);
                painter.paint(g, width, height, panX, panY, false);
            } finally {
                g.dispose();
            }
            Rectangle painted = paintedBounds(strip);
            if (painted != null) {
                // The last strip may hang below the view; nothing is drawn there to count.
                painted.translate(0, y);
                all = all == null ? painted : all.union(painted);
            }
        }
        return all == null ? null : all.intersection(new Rectangle(0, 0, width, height));
    }

    private static boolean fits(long width, long height) {
        return width <= Integer.MAX_VALUE && height <= Integer.MAX_VALUE && width * height <= MAX_PIXELS;
    }

    private static void requireFits(long width, long height) throws TooLargeException {
        if (!fits(width, height)) {
            throw new TooLargeException();
        }
    }

    /**
     * Text is smoothed in grey: an image has no screen to take smoothing from, and the
     * coloured fringes of sub-pixel smoothing suit only the screen they were made for.
     */
    private static void applyHints(Graphics2D g) {
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON);
    }

    /** The smallest box holding every pixel that is not fully transparent, or null if none is. */
    static Rectangle paintedBounds(BufferedImage argb) {
        int width = argb.getWidth();
        int height = argb.getHeight();
        int[] pixels = ((DataBufferInt) argb.getRaster().getDataBuffer()).getData();
        int minX = width;
        int maxX = -1;
        int minY = height;
        int maxY = -1;
        for (int y = 0; y < height; y++) {
            int row = y * width;
            int first = 0;
            while (first < width && (pixels[row + first] >>> 24) == 0) {
                first++;
            }
            if (first == width) {
                continue;
            }
            int last = width - 1;
            while ((pixels[row + last] >>> 24) == 0) {
                last--;
            }
            minX = Math.min(minX, first);
            maxX = Math.max(maxX, last);
            minY = Math.min(minY, y);
            maxY = y;
        }
        return maxX < 0 ? null : new Rectangle(minX, minY, maxX - minX + 1, maxY - minY + 1);
    }
}
