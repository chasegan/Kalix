package com.kalix.ide.managers;

import com.kalix.ide.cli.JsonMessage;
import com.kalix.ide.cli.JsonStdioProtocol;
import com.kalix.ide.cli.JsonStdioTypes;
import com.kalix.ide.cli.SessionManager;
import com.kalix.ide.flowviz.data.TimeSeriesData;
import com.kalix.ide.io.pixie.PixieCodec;
import com.kalix.ide.preferences.PreferenceKeys;
import com.fasterxml.jackson.core.StreamReadConstraints;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.LocalDateTime;
import java.time.ZoneOffset;
import java.time.format.DateTimeFormatter;
import java.util.Base64;
import java.util.List;
import java.util.Map;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.LinkedBlockingQueue;
/* Wire formats accepted on get_result responses. */

/**
 * Manages asynchronous fetching and caching of timeseries data from kalixcli sessions.
 *
 * <h2>Caching Strategy</h2>
 * Cache keys use format: {@code kalixcliUid:seriesName}
 * <ul>
 *   <li>{@code kalixcliUid} - Unique ID of the Kalix CLI process (persists across runs on same session)</li>
 *   <li>{@code seriesName} - Full series name (e.g., "node.mygr4j.ds_1")</li>
 * </ul>
 *
 * <h2>IMPORTANT: Cache Invalidation</h2>
 * Because {@code kalixcliUid} persists when a session runs multiple simulations, cached data
 * becomes stale when a new run completes. Callers MUST call {@link #clearCacheForSession}
 * when a run completes to invalidate stale data. {@link com.kalix.ide.windows.LastRunTracker}
 * does so when Last changes.
 *
 * <h2>Two-Level Cache</h2>
 * <ul>
 *   <li>{@code cache} - In-progress requests (CompletableFuture)</li>
 *   <li>{@code completedCache} - Completed data (TimeSeriesData)</li>
 * </ul>
 *
 * <h2>Usage</h2>
 * <ol>
 *   <li>Call {@link #requestTimeSeries} - returns CompletableFuture</li>
 *   <li>On completion, callback receives TimeSeriesData</li>
 *   <li>Data is automatically cached for future requests</li>
 *   <li>Call {@link #clearCacheForSession} when run completes to invalidate</li>
 * </ol>
 *
 * @see com.kalix.ide.windows.LastRunTracker
 */
public class TimeSeriesRequestManager {
    private static final Logger logger = LoggerFactory.getLogger(TimeSeriesRequestManager.class);

    // Core dependencies
    private final SessionManager sessionManager;
    private final ObjectMapper objectMapper = createObjectMapper();

    private static ObjectMapper createObjectMapper() {
        ObjectMapper m = new ObjectMapper();
        // Lift the 20MB default string limit so large get_result payloads parse.
        m.getFactory().setStreamReadConstraints(
            StreamReadConstraints.builder().maxStringLength(Integer.MAX_VALUE).build());
        return m;
    }

    // Request queue - sequential processing required by STDIO protocol
    private final ExecutorService requestExecutor;
    private final BlockingQueue<TimeSeriesRequest> requestQueue;

    // === TWO-LEVEL CACHE ===
    // Keys are "kalixcliUid:seriesName" - NOTE: kalixcliUid persists across runs!
    // Must call clearCacheForSession() when a run completes to invalidate stale data
    private final Map<String, CompletableFuture<TimeSeriesData>> cache;         // In-progress requests
    private final Map<String, TimeSeriesData> completedCache;                    // Completed data

    /**
     * Represents a timeseries fetch request
     */
    private static class TimeSeriesRequest {
        final String sessionKey;
        final String seriesName;
        final CompletableFuture<TimeSeriesData> future;

        TimeSeriesRequest(String sessionKey, String seriesName, CompletableFuture<TimeSeriesData> future) {
            this.sessionKey = sessionKey;
            this.seriesName = seriesName;
            this.future = future;
        }
    }

    /**
     * How long a single get_result may stay pending before its future fails. Generous:
     * a multi-decade hourly series is ~20MB of base64 over the pipe plus a decode.
     */
    private static final long REQUEST_TIMEOUT_SECONDS = 60;

    public TimeSeriesRequestManager(SessionManager sessionManager) {
        this.sessionManager = sessionManager;
        this.requestExecutor = Executors.newSingleThreadExecutor(r -> {
            Thread t = new Thread(r, "TimeSeries-Request-Thread");
            t.setDaemon(true);
            return t;
        });
        this.requestQueue = new LinkedBlockingQueue<>();
        this.cache = new ConcurrentHashMap<>();
        this.completedCache = new ConcurrentHashMap<>();

        // A dead session can never answer: fail its pending futures so consumers see
        // an error instead of "Loading..." forever - and so the stuck cache entry
        // doesn't block every retry of that series for the session's lifetime.
        sessionManager.addSessionEventListener(event -> {
            SessionManager.SessionState state = event.getNewState();
            if (state == SessionManager.SessionState.TERMINATED
                    || state == SessionManager.SessionState.ERROR) {
                failPendingFuturesForSession(event.getSessionKey(),
                    "Session " + state.name().toLowerCase() + " before responding");
            }
        });

        // Start the request processing loop
        startRequestProcessor();
    }

    /** Fails and removes every in-flight future belonging to the given session. */
    private void failPendingFuturesForSession(String sessionKey, String reason) {
        String kalixcliUid = getKalixcliUid(sessionKey);
        if (kalixcliUid == null) {
            return;
        }
        String prefix = kalixcliUid + ":";
        cache.entrySet().removeIf(entry -> {
            if (entry.getKey().startsWith(prefix)) {
                entry.getValue().completeExceptionally(new RuntimeException(reason));
                return true;
            }
            return false;
        });
    }

    /**
     * Request timeseries data for a specific output series.
     * Returns immediately with a CompletableFuture that will complete when data is available.
     *
     * @param sessionKey The session containing the model run
     * @param seriesName The full series name (e.g., "node.my_gr4j_node.dsflow")
     * @return CompletableFuture that completes with TimeSeriesData or fails with exception
     */
    public CompletableFuture<TimeSeriesData> requestTimeSeries(String sessionKey, String seriesName) {
        // Get the Kalixcli UID for consistent cache keys
        String kalixcliUid = getKalixcliUid(sessionKey);
        if (kalixcliUid == null) {
            return CompletableFuture.failedFuture(new RuntimeException("Session not found or Kalixcli UID not available: " + sessionKey));
        }

        // Create cache key using Kalixcli UID
        String cacheKey = kalixcliUid + ":" + seriesName;

        TimeSeriesData cachedData = completedCache.get(cacheKey);
        if (cachedData != null) {
            return CompletableFuture.completedFuture(cachedData);
        }

        // One request in flight per series. The engine's reply names the series, not
        // the request, so two callers asking for the same series at once must share
        // one future: the check and the insert are atomic, and only the caller whose
        // future went in sends the request. The mapping function touches nothing that
        // could complete the future, so no callback can re-enter the map inside it.
        CompletableFuture<TimeSeriesData> fresh = new CompletableFuture<>();
        CompletableFuture<TimeSeriesData> future = cache.computeIfAbsent(cacheKey, key -> {
            requestQueue.add(new TimeSeriesRequest(sessionKey, seriesName, fresh)); // unbounded: never fails
            return fresh;
        });
        if (future == fresh) {
            // The timeout is a backstop for a reply that never arrives (wedged CLI,
            // message lost): without it the stuck entry makes the series permanently
            // unfetchable for this session.
            fresh.orTimeout(REQUEST_TIMEOUT_SECONDS, java.util.concurrent.TimeUnit.SECONDS)
                 .whenComplete((data, throwable) -> {
                     if (throwable != null) {
                         cache.remove(cacheKey, fresh);
                     }
                 });
        }
        return future;
    }

    /**
     * Drops one series from the completed cache, for a caller that fetched it to read once
     * (summing it into a derived series, say) and would otherwise leave it held for the
     * life of the run. A request in flight is untouched. Nothing happens if the series is
     * not cached.
     */
    public void forgetCompleted(String sessionKey, String seriesName) {
        String kalixcliUid = getKalixcliUid(sessionKey);
        if (kalixcliUid != null) {
            completedCache.remove(kalixcliUid + ":" + seriesName);
        }
    }

    /**
     * Get timeseries data from cache if available
     * @param sessionKey The session key (IDE identifier)
     * @param seriesName The series name
     * @return TimeSeriesData if cached, null otherwise
     */
    public TimeSeriesData getTimeSeriesFromCache(String sessionKey, String seriesName) {
        String kalixcliUid = getKalixcliUid(sessionKey);
        if (kalixcliUid == null) return null;

        String cacheKey = kalixcliUid + ":" + seriesName;
        return completedCache.get(cacheKey);
    }


    /**
     * Clear all cached timeseries data for a session.
     * Call this when a new run completes on the session to invalidate stale data.
     * @param sessionKey The session key (IDE identifier)
     */
    public void clearCacheForSession(String sessionKey) {
        String kalixcliUid = getKalixcliUid(sessionKey);
        if (kalixcliUid == null) return;
        clearCacheForKalixcliUid(kalixcliUid);
        logger.debug("Cleared cache for session {} (kalixcliUid: {})", sessionKey, kalixcliUid);
    }

    /**
     * Clears all cached data for a kalixcli UID directly. Use this when the session has
     * already left the session manager (run removal) - {@link #clearCacheForSession}
     * cannot resolve the UID for a removed session, and its cache entries would
     * otherwise be unreachable forever.
     *
     * @param kalixcliUid the CLI-assigned session UID whose entries should be dropped
     */
    public void clearCacheForKalixcliUid(String kalixcliUid) {
        String prefix = kalixcliUid + ":";

        // Remove from completed cache
        completedCache.keySet().removeIf(key -> key.startsWith(prefix));

        // Remove from in-progress cache (cancel pending futures)
        cache.entrySet().removeIf(entry -> {
            if (entry.getKey().startsWith(prefix)) {
                entry.getValue().cancel(false);
                return true;
            }
            return false;
        });
    }

    /**
     * Helper method to get Kalixcli UID from sessionKey
     */
    private String getKalixcliUid(String sessionKey) {
        try {
            return sessionManager.getSession(sessionKey)
                    .map(SessionManager.KalixSession::getKalixcliUid)
                    .orElse(null);
        } catch (Exception e) {
            logger.warn("Failed to get Kalixcli UID for session key: {}", sessionKey);
            return null;
        }
    }

    /**
     * Start the background thread that processes requests sequentially
     */
    private void startRequestProcessor() {
        requestExecutor.submit(() -> {
            while (!Thread.currentThread().isInterrupted()) {
                try {
                    TimeSeriesRequest request = requestQueue.take();
                    processRequest(request);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    break;
                } catch (Exception e) {
                    logger.error("Error in request processor", e);
                }
            }
        });
    }

    /**
     * Process a single timeseries request
     */
    private void processRequest(TimeSeriesRequest request) {
        // Get Kalixcli UID for consistent cache key
        String kalixcliUid = getKalixcliUid(request.sessionKey);
        if (kalixcliUid == null) {
            request.future.completeExceptionally(new RuntimeException("Kalixcli UID not available for: " + request.sessionKey));
            return;
        }

        String cacheKey = kalixcliUid + ":" + request.seriesName;

        try {
            // Wire format is user-configurable via Preferences > Data & Visualization.
            String format = PreferenceKeys.STDIO_DATA_FORMAT.get();
            if (!"pixie".equals(format) && !"csv".equals(format)) {
                format = "pixie"; // defensive: unknown saved value falls back to default
            }
            String command = JsonStdioProtocol.Commands.getResult(request.seriesName, format);

            // Send command
            sessionManager.sendCommand(request.sessionKey, command)
                .exceptionally(throwable -> {
                    logger.error("Failed to send timeseries request for {}", request.seriesName, throwable);
                    cache.remove(cacheKey, request.future);
                    request.future.completeExceptionally(throwable);
                    return null;
                });

        } catch (Exception e) {
            logger.error("Failed to process timeseries request for {}", request.seriesName, e);
            cache.remove(cacheKey, request.future);
            request.future.completeExceptionally(e);
        }
    }

    /**
     * Handles a reply to a get_result command: the {@code res} carrying the series, or the
     * {@code err} naming the command. Either is matched to its pending request by the
     * series name it carries ({@code r.series_name} or {@code p.series_name}), never by
     * arrival order: requests are sent ahead and the engine answers them in its own
     * order. The message arrives already parsed by SessionManager - these responses
     * carry multi-MB base64 payloads, so no re-serialize/re-parse happens on this path.
     */
    public void handleGetResultReply(JsonMessage.SystemMessage message) {
        if (!"get_result".equals(message.getCommand())) {
            return;
        }
        String kalixcliUid = message.getSessionId() != null ? message.getSessionId() : "";

        if (message.systemMessageType() == JsonStdioTypes.SystemMessageType.ERROR) {
            JsonNode params = message.getParameters();
            String seriesName = params != null ? params.path("series_name").asText() : "";
            String errMsg = message.getErrorMessage() != null
                ? message.getErrorMessage() : "get_result failed";
            logger.warn("get_result failed for '{}': {}", seriesName, errMsg);
            // Without p (an engine predating the echo) the request cannot be identified;
            // its 60 s backstop still fails it.
            if (!seriesName.isEmpty()) {
                failPendingFuture(kalixcliUid + ":" + seriesName,
                    new RuntimeException("get_result failed: " + errMsg));
            }
            return;
        }

        JsonNode result = message.getResult();
        String seriesName = result != null ? result.path("series_name").asText() : "";
        String cacheKey = kalixcliUid + ":" + seriesName;
        String dataString = result != null ? result.path("data").asText() : "";
        // Format defaults to "pixie" if the field is absent (older responses or defensive fallback).
        String format = result != null ? result.path("format").asText("pixie") : "pixie";
        try {
            handleTimeSeriesResult(seriesName, dataString, kalixcliUid, format, result);
        } catch (Exception e) {
            logger.error("Failed to process get_result for '{}'", seriesName, e);
            failPendingFuture(cacheKey, e);
        }
    }

    /**
     * Remove the in-progress future for the given cacheKey and complete it exceptionally.
     * Safe to call when no future is pending.
     */
    private void failPendingFuture(String cacheKey, Throwable cause) {
        CompletableFuture<TimeSeriesData> future = cache.remove(cacheKey);
        if (future != null) {
            future.completeExceptionally(cause);
        }
    }

    /**
     * Handle the actual timeseries result data (common logic for both protocols)
     */
    private void handleTimeSeriesResult(String seriesName, String dataString, String kalixcliUid, String format,
                                        JsonNode result) throws java.io.IOException {
        // An empty series has an empty pixie payload, so only the CSV form needs its data.
        if (seriesName.isEmpty() || (dataString.isEmpty() && !"pixie".equals(format))) {
            throw new IllegalArgumentException("Invalid timeseries response: missing series_name or data");
        }

        TimeSeriesData timeSeriesData;
        switch (format) {
            case "pixie":
                JsonNode metadata = result.path("metadata");
                // The payload holds values only, so a reply without these cannot be placed
                // in time. A missing count would otherwise read as an empty series.
                if (!metadata.path("start_timestamp").isTextual()
                        || !metadata.path("timestep_seconds").isIntegralNumber()
                        || !metadata.path("total_points").isIntegralNumber()) {
                    throw new java.io.IOException("get_result reply for '" + seriesName
                        + "' lacks its start_timestamp, timestep_seconds or total_points");
                }
                timeSeriesData = decodePixiePayload(seriesName, dataString,
                    result.path("codec").asText(),
                    metadata.path("start_timestamp").asText(),
                    metadata.path("timestep_seconds").asLong(),
                    metadata.path("total_points").asInt());
                break;
            case "csv":
                timeSeriesData = decodeCsvPayload(seriesName, dataString);
                break;
            default:
                throw new IllegalArgumentException("Unsupported get_result format: '" + format + "'");
        }

        // Only responses with a live request populate the cache. A response landing
        // after clearCacheForSession (a new run just completed on the same session -
        // kalixcliUid persists across runs) is the PREVIOUS run's data; caching it
        // would serve stale results to the next fetch.
        String cacheKey = kalixcliUid + ":" + seriesName;
        CompletableFuture<TimeSeriesData> future = cache.remove(cacheKey);
        if (future == null || future.isCancelled()) {
            logger.debug("Dropping get_result response with no live request: '{}'", cacheKey);
            return;
        }
        completedCache.put(cacheKey, timeSeriesData);
        future.complete(timeSeriesData);
    }

    /**
     * Decodes a {@code get_result} pixie payload into TimeSeriesData. The payload is the
     * series' values as one block of a Pixie codec ({@code docs/pixie-format.md}),
     * base64-encoded. The block holds values only: the reply's {@code codec} field names the
     * codec, and its metadata gives the start, the timestep and the number of values.
     *
     * <p>The {@code seriesName} argument is retained for diagnostic context only — it is
     * not stored on the returned {@link TimeSeriesData}. Identity in the ref-keyed pool
     * comes from the {@link com.kalix.ide.flowviz.data.SeriesRef} the caller writes under.</p>
     */
    static TimeSeriesData decodePixiePayload(String seriesName, String base64Data, String codecName,
                                             String startTimestamp, long timestepSeconds, int totalPoints)
            throws java.io.IOException {
        PixieCodec codec = PixieCodec.byName(codecName).orElseThrow(() -> new java.io.IOException(
            "Series '" + seriesName + "' arrived in codec '" + codecName
                + "', which this version of the IDE does not know"));
        if (totalPoints < 0) {
            throw new java.io.IOException("Series '" + seriesName + "' arrived with " + totalPoints + " values");
        }
        double[] values = new double[totalPoints];
        long[] timestamps = new long[totalPoints];
        if (totalPoints > 0) {
            codec.decode(Base64.getDecoder().decode(base64Data), totalPoints, values, 0);
            long startMillis = LocalDateTime.parse(startTimestamp.trim(), DateTimeFormatter.ISO_OFFSET_DATE_TIME)
                .toInstant(ZoneOffset.UTC).toEpochMilli();
            long stepMillis = timestepSeconds * 1000L;
            for (int i = 0; i < totalPoints; i++) {
                timestamps[i] = startMillis + i * stepMillis;
            }
        }
        // Both arrays are ours alone, so hand them over rather than have them copied.
        return TimeSeriesData.adopting(timestamps, values);
    }

    /**
     * Decode a CSV-format timeseries payload into TimeSeriesData.
     * Format: "start_timestamp,timestep_seconds,value1,value2,..."
     *
     * <p>The {@code seriesName} argument is retained for diagnostic context only — it is
     * not stored on the returned {@link TimeSeriesData}. Identity in the ref-keyed pool
     * comes from the {@link com.kalix.ide.flowviz.data.SeriesRef} the caller writes under.</p>
     */
    static TimeSeriesData decodeCsvPayload(String seriesName, String dataString) {
        String[] parts = dataString.split(",");
        if (parts.length < 3) {
            throw new IllegalArgumentException("Invalid timeseries data format: need at least start_timestamp, timestep, and one value");
        }

        LocalDateTime startTime =
            LocalDateTime.parse(parts[0].trim(), DateTimeFormatter.ISO_OFFSET_DATE_TIME);
        long timestepSeconds = Long.parseLong(parts[1].trim());

        int valueCount = parts.length - 2;
        LocalDateTime[] dateTimes = new LocalDateTime[valueCount];
        double[] values = new double[valueCount];

        for (int i = 0; i < valueCount; i++) {
            dateTimes[i] = startTime.plusSeconds(i * timestepSeconds);
            try {
                values[i] = Double.parseDouble(parts[i + 2].trim());
            } catch (NumberFormatException e) {
                values[i] = Double.NaN;
            }
        }
        return new TimeSeriesData(dateTimes, values);
    }
}