package com.kalix.ide;

import javax.swing.AbstractAction;
import javax.swing.ActionMap;
import javax.swing.InputMap;
import javax.swing.JPanel;
import javax.swing.KeyStroke;
import javax.swing.SwingUtilities;
import javax.swing.UIManager;
import java.awt.BasicStroke;
import java.awt.Color;
import java.awt.Cursor;
import java.awt.Graphics;
import java.awt.Graphics2D;
import java.awt.Point;
import java.awt.Rectangle;
import java.awt.RenderingHints;
import java.awt.Toolkit;
import java.awt.event.ActionEvent;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.awt.event.MouseWheelEvent;
import java.awt.event.InputEvent;
import java.awt.event.KeyEvent;
import java.awt.geom.Arc2D;
import java.awt.geom.Point2D;
import java.awt.geom.Rectangle2D;
import java.awt.image.BufferedImage;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

import com.kalix.ide.model.ClusterCollapse;
import com.kalix.ide.rendering.ClusterHandles;
import com.kalix.ide.rendering.MapLayers;
import com.kalix.ide.model.HydrologicalModel;
import com.kalix.ide.model.ModelLink;
import com.kalix.ide.model.ModelNode;
import com.kalix.ide.interaction.ClusterCollapseManager;
import com.kalix.ide.interaction.LinkDragManager;
import com.kalix.ide.interaction.MapClipboardManager;
import com.kalix.ide.interaction.MapContextMenuManager;
import com.kalix.ide.interaction.MapInteractionManager;
import com.kalix.ide.interaction.MapSearchManager;
import com.kalix.ide.interaction.TextCoordinateUpdater;
import com.kalix.ide.interaction.WheelNavigation;
import com.kalix.ide.editor.EnhancedTextEditor;
import com.kalix.ide.themes.NodeTheme;
import com.kalix.ide.rendering.MapImage;
import com.kalix.ide.rendering.MapRenderer;
import com.kalix.ide.rendering.NodeLabelMode;
import com.kalix.ide.constants.AppShortcut;
import com.kalix.ide.constants.UIConstants;

public class MapPanel extends JPanel {

    /** Bound property fired by {@link #setShowGridlines}. */
    public static final String SHOW_GRIDLINES_PROPERTY = "showGridlines";
    /** Bound property fired by {@link #setLabelMode}. */
    public static final String LABEL_MODE_PROPERTY = "labelMode";
    /** Bound property fired by {@link #setShowClusterBoxes}. */
    public static final String SHOW_CLUSTER_BOXES_PROPERTY = "showClusterBoxes";

    /**
     * The rotation cursor, drawn once on first use.
     *
     * <p>Deliberately not a {@code static final} initialiser. Building it renders an
     * antialiased image and asks the toolkit for a custom cursor — work that ran at
     * class-load for every user whether or not they ever rotated, and, worse, could throw
     * during static initialisation. An {@code ExceptionInInitializerError} there does not
     * cost a cursor; it makes {@code MapPanel} permanently unloadable for the life of the
     * JVM, taking the whole map with it. Deferred, the same failure would cost only the
     * cursor.
     *
     * <p>Unsynchronised on purpose: every read is from a mouse handler, so this is
     * EDT-confined. Double-checked locking here would be cargo cult.
     */
    private static Cursor rotateCursor;

    private double zoomLevel = 1.0;
    // Use centralized UI constants
    private static final double ZOOM_FACTOR = UIConstants.Zoom.ZOOM_FACTOR;

    // Panning variables
    private double panX = 0.0;
    private double panY = 0.0;

    // True when a zoom-to-fit was requested before the panel had a real size
    // (e.g. an inactive tab restored at startup). The fit is completed the first
    // time the panel is laid out with non-zero dimensions; see componentResized below.
    private boolean pendingZoomToFit = false;
    private Point lastPanPoint = null;
    // The button whose drag is panning (left on empty map, or middle); NOBUTTON when none
    private int panButton = MouseEvent.NOBUTTON;

    /**
     * Trackpad navigation: plain scroll pans instead of zooming. An application
     * preference set by {@code KalixIDE} on every map, never per-model view state.
     */
    private boolean trackpadNavigation = false;

    // Click tracking for node navigation
    private Point clickStartPoint = null;
    private String clickedNodeName = null;
    // The cluster whose icon, box name or proxy was pressed, for its navigation on release
    private String clickedClusterName = null;

    // Rectangle selection state
    private boolean isRectangleSelecting = false;
    private Point rectangleStartPoint = null;
    private Point rectangleCurrentPoint = null;

    // Mouse hover tracking for coordinate display
    private double mouseWorldX = 0;
    private double mouseWorldY = 0;
    private boolean mouseInPanel = false;
    
    // Node rendering constants (centralized in UIConstants)
    private static final int NODE_SIZE = UIConstants.Map.NODE_SIZE;

    // Model integration
    private final HydrologicalModel model;
    private final NodeTheme nodeTheme = new NodeTheme();

    // Interaction management (constructor-wired; the panel is per-document)
    private final MapInteractionManager interactionManager;
    private final MapContextMenuManager contextMenuManager;
    private final MapClipboardManager clipboardManager;
    private final MapSearchManager mapSearchManager;
    private final LinkDragManager linkDragManager;
    private final EnhancedTextEditor textEditor;

    // Rendering
    private final MapRenderer mapRenderer = new MapRenderer();

    // Display settings
    private boolean showGridlines = true;
    private boolean showClusterBoxes = true;
    private NodeLabelMode labelMode = NodeLabelMode.NAMES;

    private final ClusterCollapse clusterCollapse = new ClusterCollapse();

    /** The one writer of {@link #clusterCollapse}; the panel repaints on each of its changes. */
    private final ClusterCollapseManager collapseManager;

    /**
     * Node whose label changes because the mouse is over it. Only ever set while
     * {@link #labelMode} reveals on hover — in names mode there is nothing to
     * reveal, so the hover hit-test is skipped entirely rather than computed and
     * discarded (mouseMoved fires continuously; getNodeAtPoint is a linear scan).
     */
    private String hoveredNodeName = null;

    /** As {@link #hoveredNodeName}, for a collapsed cluster's icon (clusters.md rule 8). */
    private String hoveredClusterName = null;

    // Theme management (optional - for enhanced unified theme support)

    /**
     * Creates a map panel permanently bound to one document's model and editor.
     * All collaborators (interaction, clipboard, context menu, search, text sync)
     * are wired here, symmetrically and exactly once — there is no re-wiring
     * entry point to call in the wrong order, and no stale model listener to leak.
     *
     * @param model      the document's data model (never null)
     * @param textEditor the document's editor, for bidirectional text sync (never null)
     */
    public MapPanel(HydrologicalModel model, EnhancedTextEditor textEditor) {
        this.model = Objects.requireNonNull(model, "model");
        this.textEditor = Objects.requireNonNull(textEditor, "textEditor");

        // Theme colours are resolved by updateUI(), which JPanel's constructor has
        // already run by this point (and which re-runs on every LaF switch).

        // Enable keyboard focus for delete key handling
        setFocusable(true);

        setupKeyBindings();
        setupMouseListeners();

        // Repaint whenever the model changes. The panel lives exactly as long as its
        // model (both owned by the same KalixDocument), so this listener never leaks.
        model.addChangeListener(event -> repaint());

        TextCoordinateUpdater textUpdater = new TextCoordinateUpdater(textEditor);
        this.interactionManager = new MapInteractionManager(this, model, textUpdater);
        this.collapseManager = new ClusterCollapseManager(model, clusterCollapse);
        collapseManager.addListener(this::repaint);
        this.clipboardManager = new MapClipboardManager(model, textEditor, textUpdater, collapseManager);
        this.mapSearchManager = new MapSearchManager(this, model);
        this.contextMenuManager = new MapContextMenuManager(this, interactionManager, model, collapseManager);
        this.contextMenuManager.setMapSearchManager(mapSearchManager);
        this.contextMenuManager.setClipboardManager(clipboardManager);
        this.contextMenuManager.setTextEditor(textEditor);
        this.linkDragManager = new LinkDragManager(this, model, textEditor, mapRenderer);
    }

    /**
     * Completes a deferred zoom-to-fit the moment the layout manager gives this panel a
     * real size. Doing it here (synchronously during validation) rather than via a
     * {@code componentResized} listener means the fit is applied before the panel's first
     * paint in that cycle, avoiding a visible "draw then re-zoom" flicker for tabs whose
     * map was never sized when their model loaded (e.g. inactive tabs restored at startup).
     */
    @Override
    public void setBounds(int x, int y, int width, int height) {
        super.setBounds(x, y, width, height);
        if (pendingZoomToFit && width > 0 && height > 0) {
            zoomToFit();
        }
    }

    /**
     * Re-resolves the theme-derived background whenever the look-and-feel changes.
     * ThemeManager runs {@code SwingUtilities.updateComponentTreeUI} over the main
     * frame on a theme switch; with every document's map mounted inside its tab,
     * that walk reaches all of them — no per-activation catch-up needed. Also runs
     * during construction (from JPanel's constructor), which is safe:
     * {@link #updateThemeColors()} reads only UIManager and calls inherited
     * {@code setBackground}/{@code repaint} — no MapPanel-declared state.
     */
    @Override
    public void updateUI() {
        super.updateUI();
        updateThemeColors();
    }

    /** The rotation cursor, built on first use. EDT-confined; see the field. */
    private static Cursor rotateCursor() {
        if (rotateCursor == null) {
            rotateCursor = createRotateCursor();
        }
        return rotateCursor;
    }

    /**
     * Creates a custom rotation cursor: a circular arc with an arrowhead.
     */
    private static Cursor createRotateCursor() {
        int size = 32;
        BufferedImage img = new BufferedImage(size, size, BufferedImage.TYPE_INT_ARGB);
        Graphics2D g = img.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_STROKE_CONTROL, RenderingHints.VALUE_STROKE_PURE);

        int cx = size / 2;
        int cy = size / 2;
        int radius = 8;

        Arc2D arc = new Arc2D.Double(
            cx - radius, cy - radius, radius * 2, radius * 2,
            -20, 300, Arc2D.OPEN
        );

        // Inward tick endpoints at the end of the arc (at -20 degrees)
        double endAngle = Math.toRadians(-20);
        int outerX = (int) Math.round(cx + radius * Math.cos(endAngle));
        int outerY = (int) Math.round(cy - radius * Math.sin(endAngle));
        int innerX = (int) Math.round(cx + radius * 0.3 * Math.cos(endAngle));
        int innerY = (int) Math.round(cy - radius * 0.3 * Math.sin(endAngle));

        // First pass: white outline (thicker)
        g.setColor(Color.WHITE);
        g.setStroke(new BasicStroke(4.0f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
        g.draw(arc);
        g.drawLine(outerX, outerY, innerX, innerY);

        // Second pass: black foreground (thinner)
        g.setColor(Color.BLACK);
        g.setStroke(new BasicStroke(2.0f, BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
        g.draw(arc);
        g.drawLine(outerX, outerY, innerX, innerY);

        g.dispose();

        Toolkit toolkit = Toolkit.getDefaultToolkit();
        return toolkit.createCustomCursor(img, new Point(cx, cy), "rotate");
    }

    private void setupMouseListeners() {
        MouseAdapter panningHandler = new MouseAdapter() {
            @Override
            public void mousePressed(MouseEvent e) {
                // Left and middle never interrupt each other: a press of one while the
                // other is held is ignored, and so is its release (see mouseReleased).
                if ((SwingUtilities.isMiddleMouseButton(e) && isHeld(e, MouseEvent.BUTTON1))
                    || (SwingUtilities.isLeftMouseButton(e) && isHeld(e, MouseEvent.BUTTON2))) {
                    return;
                }

                // A pan whose release was lost must not carry into this gesture.
                if (panButton != MouseEvent.NOBUTTON && !isHeld(e, panButton)) {
                    endPan();
                }

                // Any new press ends a link drag: a release that never arrived (e.g. taken
                // by a popup) must not leave one running.
                if (linkDragManager.isDragging()) {
                    linkDragManager.cancel();
                }

                // Middle-drag pans from anywhere — over nodes too, and without touching the
                // selection (the Blender/Houdini/QGIS idiom).
                if (SwingUtilities.isMiddleMouseButton(e)) {
                    requestFocusInWindow();
                    startPan(e.getPoint(), MouseEvent.BUTTON2);
                    return;
                }

                // Right-click: show context menu.
                //
                // Deliberately isRightMouseButton and not the conventional isPopupTrigger:
                // on macOS a Ctrl+left-click is a popup trigger, and Ctrl+left-click is the
                // gesture that starts a rotation (see below). Honouring isPopupTrigger would
                // open this menu instead of rotating, costing the gesture entirely. The
                // trade is that macOS users reach this menu by right-click only.
                if (SwingUtilities.isRightMouseButton(e)) {
                    requestFocusInWindow();
                    if (contextMenuManager != null) {
                        contextMenuManager.showContextMenu(e.getPoint(), e);
                    }
                    return;
                }

                if (SwingUtilities.isLeftMouseButton(e)) {
                    // Request focus for keyboard events (delete key)
                    requestFocusInWindow();
                    
                    // As clusters.md, "Hit-testing": icon, then node, then box name or proxy.
                    String clusterAtPoint = getClusterAtPoint(e.getPoint());
                    String nodeAtPoint = clusterAtPoint == null ? getNodeAtPoint(e.getPoint()) : null;

                    // Store click information for potential navigation
                    clickStartPoint = new Point(e.getPoint());
                    clickedNodeName = nodeAtPoint;
                    clickedClusterName = clusterAtPoint;

                    // A press in the ring just outside a node (not on any node) drags out a
                    // new link. Shift keeps its meaning of rectangle selection.
                    String ringNode = nodeAtPoint == null && clusterAtPoint == null && !e.isShiftDown()
                        ? linkDragManager.ringNodeAt(e.getPoint()) : null;

                    // Check for Ctrl+click rotation start (anywhere on the map)
                    boolean isCtrlDown = e.isControlDown() || e.isMetaDown();
                    if (isCtrlDown && interactionManager != null && interactionManager.canStartRotation()) {
                        // Ctrl held with multiple nodes selected — start rotation
                        interactionManager.startDrag(e.getPoint(), true);
                        setCursor(rotateCursor());
                    } else if (clusterAtPoint != null) {
                        // As a node: a click on a selected cluster keeps the selection, for
                        // a drag; navigation waits for the release.
                        if (e.isShiftDown() || !isClusterSelected(clusterAtPoint)) {
                            handleClusterSelection(clusterAtPoint, e.isShiftDown());
                        }
                    } else if (nodeAtPoint != null) {
                        // Check if clicking on an already selected node
                        boolean nodeWasSelected = model.isNodeSelected(nodeAtPoint);

                        if (nodeWasSelected && !e.isShiftDown()) {
                            // Clicking on already selected node without Shift - preserve selection
                            // Don't start drag here - wait for mouseDragged event
                        } else {
                            // Clicking on unselected node, or Shift+clicking - handle selection normally
                            handleNodeSelection(nodeAtPoint, e.isShiftDown());
                            // Don't start drag here - wait for mouseDragged event
                        }

                        // Navigation to the node's definition happens on mouseReleased,
                        // once we know this was a click and not the start of a drag —
                        // navigating here moved the editor caret on every drag.
                    } else if (ringNode != null) {
                        linkDragManager.startDrag(ringNode, e.getPoint());
                    } else {
                        // Not clicking on a node - check for links
                        ModelLink linkAtPoint = getLinkAtPoint(e.getPoint());

                        if (linkAtPoint != null) {
                            // Clicking on a link - handle link selection
                            handleLinkSelection(linkAtPoint, e.isShiftDown());
                        } else {
                            // Not clicking on node or link - start rectangle selection if Shift held, otherwise clear selection and start panning
                            if (e.isShiftDown()) {
                                // Start rectangle selection
                                isRectangleSelecting = true;
                                rectangleStartPoint = new Point(e.getPoint());
                                rectangleCurrentPoint = new Point(e.getPoint());
                                setCursor(Cursor.getPredefinedCursor(Cursor.CROSSHAIR_CURSOR));
                            } else {
                                // Clear selection and start panning
                                if (model != null) {
                                    model.clearSelection();
                                }
                                startPan(e.getPoint(), MouseEvent.BUTTON1);
                            }
                        }
                    }
                }
            }
            
            @Override
            public void mouseReleased(MouseEvent e) {
                // Only the button that owns the pan ends it; the other's press was ignored.
                if (SwingUtilities.isMiddleMouseButton(e)) {
                    if (panButton == MouseEvent.BUTTON2) {
                        endPan();
                    }
                    return;
                }
                if (panButton == MouseEvent.BUTTON2) {
                    return;
                }
                if (SwingUtilities.isLeftMouseButton(e)) {
                    if (linkDragManager.isDragging()) {
                        linkDragManager.finishDrag();
                    }

                    // End dragging if active
                    boolean wasDragging = interactionManager != null && interactionManager.isDragging();
                    if (wasDragging) {
                        interactionManager.endDrag(e.getPoint());
                    }

                    // Click (no drag) on a node: navigate to its definition in the editor
                    if (!wasDragging && clickedNodeName != null && interactionManager != null) {
                        interactionManager.handleNodeClick(clickedNodeName);
                    }
                    // A cluster's: the section of its first member in the file (clusters.md rule 11)
                    if (!wasDragging && clickedClusterName != null && interactionManager != null) {
                        List<String> members = model.getClusters().members(clickedClusterName);
                        if (!members.isEmpty()) {
                            interactionManager.handleNodeClick(members.get(0));
                        }
                    }

                    // Handle rectangle selection completion
                    if (isRectangleSelecting) {
                        completeRectangleSelection();
                        isRectangleSelecting = false;
                        rectangleStartPoint = null;
                        rectangleCurrentPoint = null;
                    }
                    
                    endPan();

                    // Clear click tracking
                    clickStartPoint = null;
                    clickedNodeName = null;
                    clickedClusterName = null;
                }
            }
            
            @Override
            public void mouseExited(MouseEvent e) {
                mouseInPanel = false;
                // Leaving the panel must retract a hover-revealed label or link ring,
                // otherwise it stays painted with the mouse nowhere near it.
                boolean linkHoverChanged = linkDragManager.updateHover(null);
                if (hoveredNodeName != null || hoveredClusterName != null || linkHoverChanged) {
                    hoveredNodeName = null;
                    hoveredClusterName = null;
                    repaint();
                } else {
                    repaintCoordinateOverlay();
                }
            }

            @Override
            public void mouseMoved(MouseEvent e) {
                mouseWorldX = toWorldX(e.getX());
                mouseWorldY = toWorldY(e.getY());
                mouseInPanel = true;

                // No button is held, so a link drag still open lost its release.
                if (linkDragManager.isDragging()) {
                    linkDragManager.cancel();
                }

                boolean hoverChanged = updateIdleHover(e);
                if (hoverChanged) {
                    // A label appeared or disappeared — the overlay clip won't cover it.
                    repaint();
                } else {
                    // Idle mouse movement only changes the coordinate overlay — repaint
                    // just that region rather than the whole panel.
                    repaintCoordinateOverlay();
                }
            }

            @Override
            public void mouseDragged(MouseEvent e) {
                // Update hover coordinates during drag too
                mouseWorldX = toWorldX(e.getX());
                mouseWorldY = toWorldY(e.getY());
                mouseInPanel = true;

                if (linkDragManager.isDragging()) {
                    linkDragManager.updateDrag(e.getPoint());
                    return;
                }

                // Check if we should start node dragging, from a node or a cluster. A drag
                // only starts once the mouse has moved past the click tolerance, so small
                // jitters while clicking never displace the node.
                if (interactionManager != null && !interactionManager.isDragging() &&
                    (clickedNodeName != null || clickedClusterName != null) && clickStartPoint != null &&
                    e.getPoint().distance(clickStartPoint) >= UIConstants.Map.DRAG_START_THRESHOLD_PX &&
                    interactionManager.canStartDrag(clickStartPoint)) {
                    // Start drag operation now that we know it's actually a drag
                    interactionManager.startDrag(clickStartPoint);
                }
                
                // Handle node dragging
                if (interactionManager != null && interactionManager.isDragging()) {
                    interactionManager.updateDrag(e.getPoint());
                    repaint();
                } else if (isRectangleSelecting && rectangleStartPoint != null) {
                    // Update rectangle selection
                    rectangleCurrentPoint = new Point(e.getPoint());
                    repaint();
                } else if (panButton != MouseEvent.NOBUTTON && lastPanPoint != null) {
                    Point currentPoint = e.getPoint();
                    panBy(currentPoint.x - lastPanPoint.x, currentPoint.y - lastPanPoint.y);
                    lastPanPoint = currentPoint;
                }
            }
        };
        
        addMouseListener(panningHandler);
        addMouseMotionListener(panningHandler);

        addMouseWheelListener(this::handleMouseWheel);
    }

    private void startPan(Point point, int button) {
        lastPanPoint = point;
        panButton = button;
        setCursor(Cursor.getPredefinedCursor(Cursor.MOVE_CURSOR));
    }

    private void endPan() {
        panButton = MouseEvent.NOBUTTON;
        lastPanPoint = null;
        setCursor(Cursor.getPredefinedCursor(Cursor.DEFAULT_CURSOR));
    }

    /** True when {@code button} is held during {@code e}. */
    private static boolean isHeld(MouseEvent e, int button) {
        return (e.getModifiersEx() & InputEvent.getMaskForButton(button)) != 0;
    }

    /**
     * Re-reads what an idle pointer is over: the hovered node, the link ring, and the
     * cursor they imply. Returns whether a hover changed, which needs a full repaint.
     */
    private boolean updateIdleHover(MouseEvent e) {
        // With labels hidden, hovering a node reveals its label. Only the
        // transition matters — an unchanged hover costs nothing beyond the
        // coordinate overlay repaint.
        boolean hoverChanged = updateHoveredNode(e.getPoint());

        // With Shift (rectangle select) or a rotation modifier held, a press would not
        // draw a link, so no ring is offered; nor over an icon, box name or proxy, which a
        // press selects first (clusters.md, "Hit-testing").
        boolean isCtrlDown = e.isControlDown() || e.isMetaDown();
        boolean rotating = isCtrlDown && interactionManager != null
            && interactionManager.canStartRotation();
        boolean noRing = rotating || e.isShiftDown()
            || getIconAtPoint(e.getPoint()) != null || getBoxNameAtPoint(e.getPoint()) != null;
        hoverChanged |= linkDragManager.updateHover(noRing ? null : e.getPoint());

        // Show rotation cursor when Ctrl is held and multiple nodes are selected,
        // and a crosshair over a node's link ring. Only touch the cursor on a state
        // change — setCursor per event is wasteful.
        Cursor desiredCursor;
        if (rotating) {
            desiredCursor = rotateCursor();
        } else if (linkDragManager.isHovering()) {
            desiredCursor = Cursor.getPredefinedCursor(Cursor.CROSSHAIR_CURSOR);
        } else {
            desiredCursor = Cursor.getPredefinedCursor(Cursor.DEFAULT_CURSOR);
        }
        if (getCursor() != desiredCursor) {
            setCursor(desiredCursor);
        }
        return hoverChanged;
    }

    /**
     * Repaints only the bottom-left zoom/coordinate overlay region. The overlay sits
     * at a fixed position, so one clip rectangle covers both the old and new text.
     */
    private void repaintCoordinateOverlay() {
        final int overlayWidth = 320;
        final int overlayHeight = 50;
        repaint(0, Math.max(0, getHeight() - overlayHeight), overlayWidth, overlayHeight);
    }
    
    /**
     * Zooms about the cursor or pans, as {@link WheelNavigation} decides.
     *
     * <p>Reads the precise rotation rather than whole notches: a trackpad reports
     * fractions of a notch, which {@code getWheelRotation()} banks until a full notch
     * and then releases as one coarse step.
     */
    private void handleMouseWheel(MouseWheelEvent e) {
        double rotation = e.getPreciseWheelRotation();
        if (rotation == 0) {
            return;
        }
        WheelNavigation action = WheelNavigation.of(
            e.isShiftDown(), e.isControlDown() || e.isMetaDown(), trackpadNavigation);
        switch (action) {
            case ZOOM -> zoomAt(e.getX(), e.getY(), Math.pow(ZOOM_FACTOR, -rotation));
            case PAN_HORIZONTAL -> panBy(-rotation * UIConstants.Zoom.WHEEL_PAN_PX, 0);
            case PAN_VERTICAL -> panBy(0, -rotation * UIConstants.Zoom.WHEEL_PAN_PX);
        }
        // The map moved under a still pointer: a pan moves the world point under it, and a
        // zoom (which keeps that point fixed) still moves the nodes around it.
        mouseWorldX = toWorldX(e.getX());
        mouseWorldY = toWorldY(e.getY());
        if (linkDragManager.isDragging()) {
            linkDragManager.updateDrag(e.getPoint());
        } else if (!isHeld(e, MouseEvent.BUTTON1) && !isHeld(e, MouseEvent.BUTTON2)
            && !isHeld(e, MouseEvent.BUTTON3)) {
            updateIdleHover(e);
        }
    }

    private void panBy(double dx, double dy) {
        panX += dx;
        panY += dy;
        repaint();
    }

    /**
     * Multiplies the zoom level by the given factor (clamped to sane bounds),
     * keeping the world point under the given screen anchor fixed.
     *
     * @param anchorScreenX Anchor X in screen coordinates
     * @param anchorScreenY Anchor Y in screen coordinates
     * @param factor Zoom multiplier (&gt;1 zooms in, &lt;1 zooms out)
     */
    private void zoomAt(double anchorScreenX, double anchorScreenY, double factor) {
        double newZoom = clampZoom(zoomLevel * factor);

        // Convert anchor position to world coordinates before zoom
        double worldX = toWorldX(anchorScreenX);
        double worldY = toWorldY(anchorScreenY);

        zoomLevel = newZoom;

        // Adjust pan so the world point under the anchor stays at the same screen position
        panX = anchorScreenX - worldX * zoomLevel;
        panY = anchorScreenY - worldY * zoomLevel;

        repaint();
    }

    private static double clampZoom(double zoom) {
        return Math.max(UIConstants.Zoom.MIN_ZOOM, Math.min(UIConstants.Zoom.MAX_ZOOM, zoom));
    }

    @Override
    protected void paintComponent(Graphics g) {
        super.paintComponent(g);
        Graphics2D g2d = (Graphics2D) g.create();


        // Delegate all rendering to MapRenderer
        Point selectionStart = isRectangleSelecting ? rectangleStartPoint : null;
        Point selectionCurrent = isRectangleSelecting ? rectangleCurrentPoint : null;

        mapRenderer.renderMap(g2d, getWidth(), getHeight(), zoomLevel, panX, panY,
                             showGridlines, showClusterBoxes, model, nodeTheme, selectionStart, selectionCurrent,
                             mouseWorldX, mouseWorldY, mouseInPanel, labelMode, hoveredNodeName, hoveredClusterName,
                             clusterCollapse);
        List<ModelNode> ghosts = ghostNodes();
        if (!ghosts.isEmpty()) {
            mapRenderer.renderGhosts(g2d, ghosts, nodeTheme, zoomLevel, panX, panY);
        }
        linkDragManager.paint(g2d);

        g2d.dispose();
    }

    
    /**
     * Sets the node color theme and triggers a repaint.
     * @param theme The new theme to use
     */
    public void setNodeTheme(NodeTheme.Theme theme) {
        nodeTheme.setTheme(theme);
        repaint();
    }
    
    /**
     * Gets the current node theme.
     * @return The current node theme
     */
    public NodeTheme.Theme getCurrentNodeTheme() {
        return nodeTheme.getCurrentTheme();
    }
    
    /**
     * Resolves the panel colours from the current UI theme. Internal to the theme
     * flow: {@link #updateUI()} is the single entry point (construction and every
     * LaF switch) — callers never invoke this directly.
     */
    private void updateThemeColors() {
        // Custom MapPanel background color from the active theme
        // (themes define MapPanel.background in resources/themes/*.properties)
        Color customMapBg = UIManager.getColor("MapPanel.background");
        if (customMapBg != null) {
            setBackground(customMapBg);
            repaint();
            return;
        }

        // Fallback to original logic
        Color bgColor = UIManager.getColor("Panel.background");

        // For light themes, keep the original white background
        if (isLightTheme()) {
            setBackground(Color.WHITE);
        } else {
            // For dark themes, use the theme's panel background color
            if (bgColor != null) {
                setBackground(bgColor);
            } else {
                // Fallback to white if theme color not available
                setBackground(Color.WHITE);
            }
        }
        repaint();
    }
    
    /**
     * Determines if the current theme is light based on the background color.
     * @return true if light theme, false if dark theme
     */
    private boolean isLightTheme() {
        Color bg = UIManager.getColor("Panel.background");
        if (bg == null) {
            return true; // Default to light theme
        }
        // Consider theme light if the sum of RGB values is >= 384 (128 * 3)
        return (bg.getRed() + bg.getGreen() + bg.getBlue()) >= 384;
    }
    
    
    /**
     * Sets whether gridlines should be shown on the map.
     * @param showGridlines true to show gridlines, false to hide them
     */
    public void setShowGridlines(boolean showGridlines) {
        boolean old = this.showGridlines;
        this.showGridlines = showGridlines;
        repaint();
        firePropertyChange(SHOW_GRIDLINES_PROPERTY, old, showGridlines);
    }
    
    /**
     * Gets whether gridlines are currently shown on the map.
     * @return true if gridlines are shown, false otherwise
     */
    public boolean isShowGridlines() {
        return showGridlines;
    }

    /**
     * Sets whether expanded clusters draw their boxes. Hidden, a box's name and proxy go with
     * it, and can't be clicked; members and collapsed icons are unchanged (clusters.md rule 6).
     */
    public void setShowClusterBoxes(boolean showClusterBoxes) {
        boolean old = this.showClusterBoxes;
        this.showClusterBoxes = showClusterBoxes;
        repaint();
        firePropertyChange(SHOW_CLUSTER_BOXES_PROPERTY, old, showClusterBoxes);
    }

    /** Whether expanded clusters draw their boxes. */
    public boolean isShowClusterBoxes() {
        return showClusterBoxes;
    }

    /**
     * Sets which text is drawn under each node (see {@link NodeLabelMode}). In every
     * mode but names, the node under the mouse still reveals its name on hover, so a
     * node can always be identified without changing mode.
     */
    public void setLabelMode(NodeLabelMode labelMode) {
        NodeLabelMode old = this.labelMode;
        this.labelMode = labelMode;
        // A mode change makes any pending hover reveal meaningless, and a mode that
        // reveals must not inherit a hover computed under one that did not.
        this.hoveredNodeName = null;
        this.hoveredClusterName = null;
        repaint();
        firePropertyChange(LABEL_MODE_PROPERTY, old, labelMode);
    }

    /** The text drawn under each node. */
    public NodeLabelMode getLabelMode() {
        return labelMode;
    }

    /** Which clusters are collapsed, to read; changes go through {@link #getCollapseManager()}. */
    public ClusterCollapse getClusterCollapse() {
        return clusterCollapse;
    }

    /** The one writer of the collapse state. Its changes repaint the map. */
    public ClusterCollapseManager getCollapseManager() {
        return collapseManager;
    }

    /**
     * Whether a node is hidden in a collapsed cluster, so never picked by its own position
     * (clusters.md, "Hit-testing").
     */
    public boolean isHidden(String node) {
        return clusterCollapse.isHidden(node, model.getClusters());
    }

    /** Whether a link is hidden: an end of it is. */
    private boolean isHidden(ModelLink link) {
        return isHidden(link.getUpstreamTerminus()) || isHidden(link.getDownstreamTerminus());
    }

    /**
     * Recomputes which node's label is revealed by hover, returning whether it changed.
     *
     * <p>In names mode there is nothing to reveal, so no hit-test is performed —
     * this is called from {@code mouseMoved}, which fires continuously, and
     * {@link #getNodeAtPoint} scans every node.</p>
     *
     * @param screenPoint current mouse position
     * @return true if the revealed node changed and the map needs repainting
     */
    private boolean updateHoveredNode(Point screenPoint) {
        // An icon is over any node under it, as for a click (clusters.md, "Hit-testing").
        String icon = labelMode.revealsOnHover() ? getIconAtPoint(screenPoint) : null;
        String hovered = labelMode.revealsOnHover() && icon == null ? getNodeAtPoint(screenPoint) : null;
        if (Objects.equals(hovered, hoveredNodeName)
                && Objects.equals(icon, hoveredClusterName)) {
            return false;
        }
        hoveredNodeName = hovered;
        hoveredClusterName = icon;
        return true;
    }

    /** The collapsed cluster whose icon the mouse is over, when the label mode reveals on hover. */
    String getHoveredClusterName() {
        return hoveredClusterName;
    }
    
    /**
     * Sets trackpad navigation: plain scroll pans (two-finger scroll), and zoom moves to
     * Ctrl/Cmd+scroll, or pinch on Windows. See {@link WheelNavigation}.
     */
    public void setTrackpadNavigation(boolean trackpadNavigation) {
        this.trackpadNavigation = trackpadNavigation;
    }

    public boolean isTrackpadNavigation() {
        return trackpadNavigation;
    }

    // View-menu zoom operations anchor at the viewport centre so the content
    // in view stays in view (zooming about the world origin walked it off-screen).

    public void zoomIn() {
        zoomAt(getWidth() / 2.0, getHeight() / 2.0, ZOOM_FACTOR);
    }

    public void zoomOut() {
        zoomAt(getWidth() / 2.0, getHeight() / 2.0, 1.0 / ZOOM_FACTOR);
    }

    public void resetZoom() {
        zoomAt(getWidth() / 2.0, getHeight() / 2.0, 1.0 / zoomLevel);
    }
    
    public void zoomToFit() {
        if (model == null || model.getAllNodes().isEmpty()) {
            return; // No nodes to fit
        }

        // The fit depends on the panel's pixel size. If we have no size yet (panel not
        // laid out, e.g. an inactive tab), defer the fit until componentResized fires
        // with a real size rather than computing a degenerate zoom of 0.
        if (getWidth() <= 0 || getHeight() <= 0) {
            pendingZoomToFit = true;
            return;
        }

        // Calculate bounding box of all nodes
        double minX = Double.POSITIVE_INFINITY;
        double minY = Double.POSITIVE_INFINITY;
        double maxX = Double.NEGATIVE_INFINITY;
        double maxY = Double.NEGATIVE_INFINITY;

        for (ModelNode node : model.getAllNodes()) {
            minX = Math.min(minX, node.getX());
            minY = Math.min(minY, node.getY());
            maxX = Math.max(maxX, node.getX());
            maxY = Math.max(maxY, node.getY());
        }

        // Calculate center point
        double centerX = (minX + maxX) / 2.0;
        double centerY = (minY + maxY) / 2.0;

        // Calculate required dimensions with buffer
        double nodeSpanX = maxX - minX;
        double nodeSpanY = maxY - minY;

        // Add buffer (5% on each side = 10% total)
        double bufferFactor = 0.1;
        double bufferedSpanX = nodeSpanX * (1.0 + bufferFactor);
        double bufferedSpanY = nodeSpanY * (1.0 + bufferFactor);

        // Handle case where all nodes are at the same location
        if (bufferedSpanX == 0) bufferedSpanX = 200; // Default span
        if (bufferedSpanY == 0) bufferedSpanY = 200; // Default span

        // Calculate zoom level to fit the content
        double scaleX = getWidth() / bufferedSpanX;
        double scaleY = getHeight() / bufferedSpanY;
        double newZoom = clampZoom(Math.min(scaleX, scaleY));

        // Calculate pan to center the content
        double newPanX = getWidth() / 2.0 - centerX * newZoom;
        double newPanY = getHeight() / 2.0 - centerY * newZoom;

        // Apply the new view settings
        zoomLevel = newZoom;
        panX = newPanX;
        panY = newPanY;

        // Fit completed against a real size; no longer pending. This also prevents the
        // componentResized hook from clobbering a user's manual zoom/pan on later resizes.
        pendingZoomToFit = false;

        repaint();
    }

    /**
     * Selects a node and centers the view on it, without triggering the
     * map→editor scroll callback. Used by the editor's "Show on Map" action and by Find….
     *
     * <p>A hidden node's cluster is expanded first, or the map would pan to a node that
     * isn't drawn, for Delete or Cut to act on unseen. The selection rule (clusters.md
     * rule 10) would leave a cluster of one collapsed, since all its members are selected.</p>
     *
     * @param nodeName The name of the node to select and center on
     */
    public void selectNodeFromEditor(String nodeName) {
        if (model == null || nodeName == null) {
            return;
        }

        ModelNode node = model.getNode(nodeName);
        if (node == null) {
            return;
        }

        if (isHidden(nodeName)) {
            collapseManager.expand(List.of(model.getClusters().clusterOf(nodeName)));
        }

        // Select the node (replace selection)
        model.selectNode(nodeName, false);

        // Center the view on the node
        panX = getWidth() / 2.0 - node.getX() * zoomLevel;
        panY = getHeight() / 2.0 - node.getY() * zoomLevel;

        repaint();
    }

    // Hit testing for node interaction
    
    /**
     * Find the node at the given screen coordinates: the one drawn on top, never a hidden one.
     * @param screenPoint Screen coordinates (mouse position)
     * @return Node name if found, null if no node at that position
     */
    public String getNodeAtPoint(Point screenPoint) {
        if (model == null) {
            return null;
        }

        ModelNode top = MapLayers.topmost(model, clusterCollapse, node -> isOnNode(screenPoint, node));
        return top == null ? null : top.getName();
    }

    /** Whether any node that isn't hidden is at the screen point; cheaper than {@link #getNodeAtPoint}. */
    public boolean isNodeAtPoint(Point screenPoint) {
        return model != null && MapLayers.any(model, clusterCollapse, node -> isOnNode(screenPoint, node));
    }

    private boolean isOnNode(Point screenPoint, ModelNode node) {
        double dx = screenPoint.x - toScreenX(node.getX());
        double dy = screenPoint.y - toScreenY(node.getY());
        return Math.sqrt(dx * dx + dy * dy) <= NODE_SIZE / 2.0;
    }

    /** The collapsed cluster whose icon is drawn on top at the screen point, or null. */
    public String getIconAtPoint(Point screenPoint) {
        if (model == null || model.getClusters().isEmpty()) {
            return null;
        }
        return ClusterHandles.at(ClusterHandles.icons(model, clusterCollapse, zoomLevel, panX, panY), screenPoint);
    }

    /**
     * The expanded cluster whose box name or proxy is drawn on top at the screen point, or
     * null; none with boxes or labels hidden.
     */
    public String getBoxNameAtPoint(Point screenPoint) {
        if (model == null || model.getClusters().isEmpty()) {
            return null;
        }
        NodeTheme.TextStyle textStyle = nodeTheme.getCurrentTextStyle();
        return ClusterHandles.at(ClusterHandles.boxNames(model, clusterCollapse,
            getFontMetrics(textStyle.getFont()), textStyle, labelMode, showClusterBoxes,
            zoomLevel, panX, panY), screenPoint);
    }

    /**
     * The map's drag and rotation handling — package-private, for tests: a rotation through
     * the mouse needs a display, for its cursor.
     */
    MapInteractionManager interactionManagerForTests() {
        return interactionManager;
    }

    /**
     * The nodes drawn as ghosts: those being dragged or rotated that are hidden in a collapsed
     * cluster. A visible node moves with the mouse, so it needs none.
     */
    List<ModelNode> ghostNodes() {
        if (interactionManager == null || !interactionManager.isDragging()) {
            return List.of();
        }
        List<ModelNode> ghosts = new ArrayList<>();
        for (String name : interactionManager.getDraggedNodes()) {
            ModelNode node = model.getNode(name);
            if (node != null && isHidden(name)) {
                ghosts.add(node);
            }
        }
        return ghosts;
    }

    /**
     * The cluster a press at the screen point acts on, or null: an icon, else, when no node is
     * there, a box name or proxy (clusters.md, "Hit-testing").
     */
    public String getClusterAtPoint(Point screenPoint) {
        String icon = getIconAtPoint(screenPoint);
        if (icon != null || isNodeAtPoint(screenPoint)) {
            return icon;
        }
        return getBoxNameAtPoint(screenPoint);
    }

    /** Whether every member of the cluster is selected. */
    public boolean isClusterSelected(String cluster) {
        return model.getSelectedNodes().containsAll(model.getClusters().members(cluster));
    }

    /**
     * A click on a cluster's icon, box name or proxy: selects all the members; Shift adds
     * them, or removes them when all are selected. Each is one batch, so the selection rule
     * never sees a cluster half selected (clusters.md rules 10, 11).
     */
    private void handleClusterSelection(String cluster, boolean addToSelection) {
        List<String> members = model.getClusters().members(cluster);
        if (addToSelection && isClusterSelected(cluster)) {
            model.deselectNodes(members);
            return;
        }
        if (!addToSelection) {
            model.clearSelection();
        }
        model.selectNodes(members);
    }

    /**
     * Find the link at the given screen coordinates.
     * @param screenPoint Screen coordinates (mouse position)
     * @return ModelLink if found, null if no link at that position
     */
    public ModelLink getLinkAtPoint(Point screenPoint) {
        if (model == null) {
            return null;
        }

        final double LINK_HIT_TOLERANCE = 8.0; // pixels

        // Check each link to see if the screen point is near the line; a link drawn to an
        // icon can't be selected (clusters.md rule 12)
        for (ModelLink link : model.getAllLinks()) {
            if (isHidden(link)) {
                continue;
            }
            // Get upstream and downstream nodes
            ModelNode upstreamNode = model.getNode(link.getUpstreamTerminus());
            ModelNode downstreamNode = model.getNode(link.getDownstreamTerminus());

            // Skip link if either node is missing
            if (upstreamNode == null || downstreamNode == null) {
                continue;
            }

            // Transform node world coordinates to screen coordinates
            double upstreamScreenX = toScreenX(upstreamNode.getX());
            double upstreamScreenY = toScreenY(upstreamNode.getY());
            double downstreamScreenX = toScreenX(downstreamNode.getX());
            double downstreamScreenY = toScreenY(downstreamNode.getY());

            // Calculate distance from point to line segment
            double distance = pointToLineDistance(screenPoint.x, screenPoint.y,
                                                 upstreamScreenX, upstreamScreenY,
                                                 downstreamScreenX, downstreamScreenY);

            if (distance <= LINK_HIT_TOLERANCE) {
                return link;
            }
        }

        return null;
    }

    /**
     * Calculate the shortest distance from a point to a line segment.
     * @param px Point X coordinate
     * @param py Point Y coordinate
     * @param x1 Line start X coordinate
     * @param y1 Line start Y coordinate
     * @param x2 Line end X coordinate
     * @param y2 Line end Y coordinate
     * @return Distance from point to line segment
     */
    private double pointToLineDistance(double px, double py, double x1, double y1, double x2, double y2) {
        // Vector from line start to line end
        double lineLength = Math.sqrt((x2 - x1) * (x2 - x1) + (y2 - y1) * (y2 - y1));

        // Handle degenerate case where line has zero length
        if (lineLength == 0) {
            return Math.sqrt((px - x1) * (px - x1) + (py - y1) * (py - y1));
        }

        // Calculate the t parameter that represents the projection of point onto the line
        double t = ((px - x1) * (x2 - x1) + (py - y1) * (y2 - y1)) / (lineLength * lineLength);

        // Clamp t to [0,1] to stay within the line segment
        t = Math.max(0, Math.min(1, t));

        // Calculate the closest point on the line segment
        double closestX = x1 + t * (x2 - x1);
        double closestY = y1 + t * (y2 - y1);

        // Return distance from point to closest point on line segment
        return Math.sqrt((px - closestX) * (px - closestX) + (py - closestY) * (py - closestY));
    }

    /**
     * Handle node selection logic.
     * @param nodeName Name of the node to select
     * @param addToSelection If true (Shift+click), add to selection; if false, replace selection
     */
    private void handleNodeSelection(String nodeName, boolean addToSelection) {
        if (model == null) {
            return;
        }
        
        if (addToSelection) {
            // Shift+click: toggle selection of this node
            if (model.isNodeSelected(nodeName)) {
                model.deselectNode(nodeName);
            } else {
                model.selectNode(nodeName, true); // Add to selection
            }
        } else {
            // Regular click: select only this node
            model.selectNode(nodeName, false); // Replace selection
        }
    }

    /**
     * Handle link selection logic.
     * @param link Link to select
     * @param addToSelection If true (Shift+click), add to selection; if false, replace selection
     */
    private void handleLinkSelection(ModelLink link, boolean addToSelection) {
        if (model == null || link == null) {
            return;
        }

        if (addToSelection) {
            // Shift+click: toggle selection of this link
            if (model.isLinkSelected(link)) {
                model.deselectLink(link);
            } else {
                model.selectLink(link, true); // Add to selection
            }
        } else {
            // Regular click: select only this link
            model.selectLink(link, false); // Replace selection
        }
    }

    // View transform
    //
    // The map has exactly one transform: screen = world * zoom + pan. It is defined
    // here and nowhere else — collaborators convert through these methods rather than
    // reading zoom/pan and re-deriving the arithmetic, which is how eight subtly
    // independent copies of it accumulated previously.
    //
    // Scalar rather than Point2D-returning: hit testing and rectangle selection call
    // these once per node per gesture, and per ADR-0004 §3.3 "no allocation in the
    // inner loop" there is no reason to allocate to move two doubles.

    /** Converts a screen X coordinate to world space. */
    public double toWorldX(double screenX) {
        return (screenX - panX) / zoomLevel;
    }

    /** Converts a screen Y coordinate to world space. */
    public double toWorldY(double screenY) {
        return (screenY - panY) / zoomLevel;
    }

    /** Converts a world X coordinate to screen space. */
    public double toScreenX(double worldX) {
        return worldX * zoomLevel + panX;
    }

    /** Converts a world Y coordinate to screen space. */
    public double toScreenY(double worldY) {
        return worldY * zoomLevel + panY;
    }

    /** Converts a screen point to world space. */
    public Point2D.Double toWorld(Point screenPoint) {
        return new Point2D.Double(toWorldX(screenPoint.x), toWorldY(screenPoint.y));
    }

    /**
     * Returns the world-space coordinate at the centre of the visible map viewport.
     */
    public Point2D.Double getCenterWorldPoint() {
        return new Point2D.Double(
            toWorldX(getWidth() / 2.0), toWorldY(getHeight() / 2.0));
    }

    /**
     * Shows the Find Node dialog for searching nodes on the map.
     */
    public void showFindNodeDialog() {
        if (mapSearchManager != null) {
            mapSearchManager.showFindDialog();
        }
    }

    // Keyboard bindings

    /**
     * Installs the map's keyboard shortcuts via InputMap/ActionMap using the
     * platform menu shortcut key (Ctrl on Windows/Linux, Cmd on macOS).
     */
    private void setupKeyBindings() {
        int menuMask = AppShortcut.menuMask();
        InputMap inputMap = getInputMap(WHEN_ANCESTOR_OF_FOCUSED_COMPONENT);

        // Find Node
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_F, menuMask), "map.find",
            this::showFindNodeDialog);

        // Undo
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_Z, menuMask), "map.undo", () -> {
            if (textEditor != null && textEditor.canUndo()) {
                textEditor.undo();
            }
        });

        // Redo: Ctrl+Y / Cmd+Y and the conventional Ctrl+Shift+Z / Cmd+Shift+Z
        Runnable redo = () -> {
            if (textEditor != null && textEditor.canRedo()) {
                textEditor.redo();
            }
        };
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_Y, menuMask), "map.redo", redo);
        inputMap.put(KeyStroke.getKeyStroke(KeyEvent.VK_Z, menuMask | InputEvent.SHIFT_DOWN_MASK), "map.redo");

        // Cut
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_X, menuMask), "map.cut", () -> {
            if (clipboardManager != null && clipboardManager.canCutOrCopy()) {
                clipboardManager.cut();
                repaint();
            }
        });

        // Copy
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_C, menuMask), "map.copy", () -> {
            if (clipboardManager != null && clipboardManager.canCutOrCopy()) {
                clipboardManager.copy();
            }
        });

        // Paste (at center of viewport)
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_V, menuMask), "map.paste", () -> {
            if (clipboardManager != null && clipboardManager.hasClipboardContent()) {
                double centerX = toWorldX(getWidth() / 2.0);
                double centerY = toWorldY(getHeight() / 2.0);
                clipboardManager.pasteAtMapLocation(centerX, centerY);
                repaint();
            }
        });

        // Delete selection
        Runnable delete = () -> {
            if (interactionManager != null && model != null &&
                (model.getSelectedNodeCount() > 0 || model.getSelectedLinkCount() > 0)) {
                interactionManager.deleteSelectedElements();
                repaint();
            }
        };
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_DELETE, 0), "map.delete", delete);
        inputMap.put(KeyStroke.getKeyStroke(KeyEvent.VK_BACK_SPACE, 0), "map.delete");

        // Cancel a link drag in progress. Enabled only mid-drag: Swing does not consume a
        // key bound to a disabled action, so Esc otherwise still reaches anyone else.
        inputMap.put(KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0), "map.cancelLinkDrag");
        getActionMap().put("map.cancelLinkDrag", new AbstractAction() {
            @Override
            public boolean isEnabled() {
                return linkDragManager.isDragging();
            }

            @Override
            public void actionPerformed(ActionEvent e) {
                linkDragManager.cancel();
            }
        });

        // Rotation-cursor preview while the modifier key itself is held. A link drag owns
        // the cursor while it runs (drop / no-drop is its only refusal feedback), so the
        // preview must not touch it then.
        Runnable previewOn = () -> {
            if (interactionManager != null && interactionManager.canStartRotation()
                    && !interactionManager.isDragging() && !linkDragManager.isDragging()) {
                setCursor(rotateCursor());
                if (linkDragManager.updateHover(null)) {
                    repaint();
                }
            }
        };
        Runnable previewOff = () -> {
            if (interactionManager != null && !interactionManager.isDragging()
                    && !linkDragManager.isDragging()) {
                setCursor(Cursor.getPredefinedCursor(Cursor.DEFAULT_CURSOR));
            }
        };
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_CONTROL, InputEvent.CTRL_DOWN_MASK, false),
            "map.rotatePreviewOn", previewOn);
        bind(inputMap, KeyStroke.getKeyStroke(KeyEvent.VK_CONTROL, 0, true),
            "map.rotatePreviewOff", previewOff);
        inputMap.put(KeyStroke.getKeyStroke(KeyEvent.VK_META, InputEvent.META_DOWN_MASK, false), "map.rotatePreviewOn");
        inputMap.put(KeyStroke.getKeyStroke(KeyEvent.VK_META, 0, true), "map.rotatePreviewOff");
    }

    /** Registers a keystroke-to-action binding on this panel. */
    private void bind(InputMap inputMap, KeyStroke keyStroke, String actionName, Runnable action) {
        inputMap.put(keyStroke, actionName);
        getActionMap().put(actionName, new AbstractAction() {
            @Override
            public void actionPerformed(ActionEvent e) {
                action.run();
            }
        });
    }


    /** Whether the world point is inside the screen rectangle, edges included. */
    private boolean contains(Rectangle rect, double worldX, double worldY) {
        double screenX = toScreenX(worldX);
        double screenY = toScreenY(worldY);
        return screenX >= rect.x && screenX <= rect.x + rect.width
            && screenY >= rect.y && screenY <= rect.y + rect.height;
    }

    /**
     * Completes the rectangle selection by selecting all nodes and links within the rectangle.
     */
    private void completeRectangleSelection() {
        if (model == null || rectangleStartPoint == null || rectangleCurrentPoint == null) {
            return;
        }

        // Calculate rectangle bounds in screen coordinates
        int x1 = rectangleStartPoint.x;
        int y1 = rectangleStartPoint.y;
        int x2 = rectangleCurrentPoint.x;
        int y2 = rectangleCurrentPoint.y;

        int rectX = Math.min(x1, x2);
        int rectY = Math.min(y1, y2);
        int rectWidth = Math.abs(x2 - x1);
        int rectHeight = Math.abs(y2 - y1);

        // Only proceed if rectangle has meaningful size
        if (rectWidth < 5 && rectHeight < 5) {
            return; // Too small to be a meaningful selection
        }

        // The nodes whose centre is inside, and every member of an icon drawn at a point
        // inside, selected in one batch so the selection rule never sees an icon half
        // selected (clusters.md rule 10).
        Rectangle rect = new Rectangle(rectX, rectY, rectWidth, rectHeight);
        List<String> inside = new ArrayList<>();
        for (ModelNode node : model.getAllNodes()) {
            if (!isHidden(node.getName()) && contains(rect, node.getX(), node.getY())) {
                inside.add(node.getName());
            }
        }
        for (MapLayers.Icon icon : MapLayers.icons(model, clusterCollapse)) {
            if (contains(rect, icon.x(), icon.y())) {
                inside.addAll(model.getClusters().members(icon.clusterName()));
            }
        }
        model.selectNodes(inside);

        // Find all links within the rectangle (check if link midpoint or any part intersects)
        for (ModelLink link : model.getAllLinks()) {
            if (isHidden(link)) {
                continue;
            }
            // Get upstream and downstream nodes
            ModelNode upstreamNode = model.getNode(link.getUpstreamTerminus());
            ModelNode downstreamNode = model.getNode(link.getDownstreamTerminus());

            // Skip link if either node is missing
            if (upstreamNode == null || downstreamNode == null) {
                continue;
            }

            // Transform node world coordinates to screen coordinates
            double upstreamScreenX = toScreenX(upstreamNode.getX());
            double upstreamScreenY = toScreenY(upstreamNode.getY());
            double downstreamScreenX = toScreenX(downstreamNode.getX());
            double downstreamScreenY = toScreenY(downstreamNode.getY());

            // Check if link intersects with the rectangle
            if (lineIntersectsRectangle(upstreamScreenX, upstreamScreenY,
                                     downstreamScreenX, downstreamScreenY,
                                     rectX, rectY, rectWidth, rectHeight)) {
                // Add to selection
                model.selectLink(link, true); // Add to selection
            }
        }
    }

    /**
     * Check if a line segment intersects with a rectangle.
     * @param x1 Line start X
     * @param y1 Line start Y
     * @param x2 Line end X
     * @param y2 Line end Y
     * @param rectX Rectangle X
     * @param rectY Rectangle Y
     * @param rectWidth Rectangle width
     * @param rectHeight Rectangle height
     * @return true if line intersects rectangle
     */
    private boolean lineIntersectsRectangle(double x1, double y1, double x2, double y2,
                                          int rectX, int rectY, int rectWidth, int rectHeight) {
        // Check if either endpoint is inside the rectangle
        if ((x1 >= rectX && x1 <= rectX + rectWidth && y1 >= rectY && y1 <= rectY + rectHeight) ||
            (x2 >= rectX && x2 <= rectX + rectWidth && y2 >= rectY && y2 <= rectY + rectHeight)) {
            return true;
        }

        // Check if line intersects any of the rectangle edges
        // Top edge
        if (lineSegmentsIntersect(x1, y1, x2, y2, rectX, rectY, rectX + rectWidth, rectY)) {
            return true;
        }
        // Bottom edge
        if (lineSegmentsIntersect(x1, y1, x2, y2, rectX, rectY + rectHeight, rectX + rectWidth, rectY + rectHeight)) {
            return true;
        }
        // Left edge
        if (lineSegmentsIntersect(x1, y1, x2, y2, rectX, rectY, rectX, rectY + rectHeight)) {
            return true;
        }
        // Right edge
        return lineSegmentsIntersect(x1, y1, x2, y2, rectX + rectWidth, rectY, rectX + rectWidth, rectY + rectHeight);
    }

    /**
     * Check if two line segments intersect.
     * @param x1 First line start X
     * @param y1 First line start Y
     * @param x2 First line end X
     * @param y2 First line end Y
     * @param x3 Second line start X
     * @param y3 Second line start Y
     * @param x4 Second line end X
     * @param y4 Second line end Y
     * @return true if segments intersect
     */
    private boolean lineSegmentsIntersect(double x1, double y1, double x2, double y2,
                                        double x3, double y3, double x4, double y4) {
        double denom = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4);
        if (Math.abs(denom) < 1e-10) {
            return false; // Lines are parallel
        }

        double t = ((x1 - x3) * (y3 - y4) - (y1 - y3) * (x3 - x4)) / denom;
        double u = -((x1 - x2) * (y1 - y3) - (y1 - y2) * (x1 - x3)) / denom;

        return t >= 0 && t <= 1 && u >= 0 && u <= 1;
    }

    /**
     * The whole diagram as an image, at the current zoom and however much of it the map
     * shows (#550). It is drawn as the map draws it, with this map's gridlines, label mode
     * and background, and its clusters collapsed or boxed as the map has them. It is drawn
     * without what belongs to the moment: selection, hover, and the zoom and location readout.
     *
     * @return the diagram as drawn, or null when the model has no nodes to draw
     * @throws MapImage.TooLargeException when the diagram is too large to draw at this zoom
     */
    public MapImage.Drawn renderImage() throws MapImage.TooLargeException {
        double minX = Double.POSITIVE_INFINITY;
        double minY = Double.POSITIVE_INFINITY;
        double maxX = Double.NEGATIVE_INFINITY;
        double maxY = Double.NEGATIVE_INFINITY;
        for (ModelNode node : model.getAllNodes()) {
            // A location that is not a number has no place on the map, and would make
            // the whole extent one.
            if (!Double.isFinite(node.getX()) || !Double.isFinite(node.getY())) {
                continue;
            }
            minX = Math.min(minX, node.getX() * zoomLevel);
            minY = Math.min(minY, node.getY() * zoomLevel);
            maxX = Math.max(maxX, node.getX() * zoomLevel);
            maxY = Math.max(maxY, node.getY() * zoomLevel);
        }
        if (minX > maxX) {
            return null;
        }
        Rectangle2D anchors = new Rectangle2D.Double(minX, minY, maxX - minX, maxY - minY);
        MapRenderer imageRenderer = MapRenderer.forImage();
        return MapImage.render(anchors, getBackground(), (g, width, height, imagePanX, imagePanY, gridlines) ->
                imageRenderer.renderMap(g, width, height, zoomLevel, imagePanX, imagePanY,
                        gridlines && showGridlines, showClusterBoxes, model, nodeTheme, null, null,
                        0, 0, false, labelMode, null, null, clusterCollapse));
    }
}
