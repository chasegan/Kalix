package com.kalix.ide.windows.optimisation;

import java.util.Map;

/**
 * Library of parameter type expressions for optimization configuration.
 * Maps parameter types to their default lin_range expressions.
 */
public class ParameterExpressionLibrary {

    // Map of parameter type to expression template (# is placeholder for counter)
    private static final Map<String, String> TYPE_EXPRESSIONS = Map.ofEntries(
        // Constants (from [const] section)
        Map.entry("constant", "lin_range(g(#),0,2)"),

        // GR4J parameters
        Map.entry("x1", "lin_range(g(#),1,1500)"),
        Map.entry("x2", "lin_range(g(#),-10,6)"),
        Map.entry("x3", "lin_range(g(#),1,500)"),
        Map.entry("x4", "lin_range(g(#),0.5,4)"),

        // GR4JSG snow and glacier parameters (ranges follow the DPIE Source plugin)
        Map.entry("tfrac", "lin_range(g(#),0,1)"),
        Map.entry("taccum", "lin_range(g(#),-3,3)"),
        Map.entry("m_rainfall", "lin_range(g(#),0,4)"),
        Map.entry("base_rainfall", "lin_range(g(#),0,3)"),
        Map.entry("m_nonrainfall", "lin_range(g(#),0,4.5)"),
        Map.entry("ddfi", "lin_range(g(#),0,10)"),
        Map.entry("tmelt", "lin_range(g(#),-3,3)"),
        Map.entry("return_flow", "lin_range(g(#),0.5,180)"),
        Map.entry("accumulation", "lin_range(g(#),0,10)"),

        // Rainfall factor parameters (node-agnostic)
        Map.entry("rf_bias", "lin_range(g(#),0.7,1.3)"),
        Map.entry("rf_d", "lin_range(g(#),0.001,0.999)"),

        // Routing parameters — a routing node reports either the non-linear
        // Muskingum pair (nlm_k, nlm_m) or piecewise-linear travel times
        // (pwl_tt_0, pwl_tt_1, ...), depending on its scheme
        Map.entry("nlm_k", "log_range(g(#),100,500000)"),
        Map.entry("nlm_m", "lin_range(g(#),0.5,1)"),
        Map.entry("pwl_tt_", "lin_range(g(#),0,5)"),

        // Loss and splitter tables: the slope of each segment (table_slope_0,
        // table_slope_1, ...). Every value from 0 to 1 gives a valid table.
        Map.entry("table_slope_", "lin_range(g(#),0,1)"),

        // Sacramento parameters. The engine offers the ratios lzpkonlzsk and
        // sarvaonpctim in place of lzpk and sarva.
        Map.entry("adimp", "log_range(g(#),1E-05,0.15)"),
        Map.entry("lzfpm", "log_range(g(#),1,300)"),
        Map.entry("lzfsm", "log_range(g(#),1,350)"),
        Map.entry("lzpkonlzsk", "log_range(g(#),0.001,1)"),
        Map.entry("lzsk", "log_range(g(#),0.001,0.9)"),
        Map.entry("lztwm", "log_range(g(#),10,600)"),
        Map.entry("pctim", "log_range(g(#),1E-05,0.11)"),
        Map.entry("pfree", "log_range(g(#),0.01,0.5)"),
        Map.entry("rexp", "log_range(g(#),1,6)"),
        Map.entry("rserv", "lin_range(g(#),0.2,0.4)"),
        Map.entry("sarvaonpctim", "log_range(g(#),0.0001,1)"),
        Map.entry("side", "log_range(g(#),1E-05,0.1)"),
        Map.entry("ssout", "log_range(g(#),1E-05,0.1)"),
        Map.entry("uzfwm", "log_range(g(#),5,155)"),
        Map.entry("uzk", "log_range(g(#),0.1,1)"),
        Map.entry("uztwm", "log_range(g(#),12,180)"),
        Map.entry("zperc", "log_range(g(#),1,600)"),
        Map.entry("laguh", "lin_range(g(#),0,3)"),

        // AWBM parameters. a1 and a2 are searched over [0, 0.5] each so that
        // a1 + a2 <= 1 holds for every candidate; the engine rejects a set
        // that breaks it as infeasible, which would waste evaluations.
        Map.entry("a1", "lin_range(g(#),0,0.5)"),
        Map.entry("a2", "lin_range(g(#),0,0.5)"),
        Map.entry("c1", "lin_range(g(#),0,50)"),
        Map.entry("c2", "lin_range(g(#),0,200)"),
        Map.entry("c3", "lin_range(g(#),0,500)"),
        Map.entry("bfi", "lin_range(g(#),0,1)"),
        Map.entry("k_base", "lin_range(g(#),0,1)"),
        Map.entry("k_surf", "lin_range(g(#),0,1)"),

        // AWBM two-tap variant (variant = two_tap): recharge taper and the upper tap
        Map.entry("inf_base", "lin_range(g(#),0,1)"),
        Map.entry("gw_sat", "lin_range(g(#),0,300)"),
        Map.entry("gw_max", "lin_range(g(#),10,500)"),
        Map.entry("k2", "lin_range(g(#),0,1)"),
        Map.entry("h_gw", "lin_range(g(#),0,200)"),

        // SURM parameters (ranges follow the Source SRG table for SURM)
        Map.entry("imp_fraction", "lin_range(g(#),0,1)"),
        Map.entry("impsc", "lin_range(g(#),0,5)"),
        Map.entry("smsc", "lin_range(g(#),1,500)"),
        Map.entry("coeff", "lin_range(g(#),0,400)"),
        Map.entry("sq", "lin_range(g(#),0,10)"),
        Map.entry("fc", "lin_range(g(#),0,500)"),
        Map.entry("rfac", "lin_range(g(#),0,1)"),
        Map.entry("bfac", "lin_range(g(#),0,1)"),
        Map.entry("sfac", "lin_range(g(#),0,1)")
    );

    /**
     * Parameter families whose members are numbered, so that every member shares
     * a single expression template keyed on the prefix.
     */
    private static final String[] INDEXED_TYPE_PREFIXES = {"rf_d", "pwl_tt_", "table_slope_"};

    /**
     * Detects the parameter type from the parameter name.
     *
     * Rules:
     * - If name starts with "const." → type is "constant"
     * - If type is an indexed family member (e.g. "rf_d2", "pwl_tt_3", "table_slope_1")
     *   → normalize to the family prefix ("rf_d", "pwl_tt_", "table_slope_")
     * - Otherwise, type is the substring after the last "."
     *
     * @param paramName The full parameter name (e.g., "node.mygr4jnode.x1")
     * @return The detected parameter type (e.g., "x1") or null if unrecognized
     */
    public static String detectParameterType(String paramName) {
        if (paramName == null) {
            return null;
        }
        if (paramName.startsWith("const.")) {
            return "constant";
        }

        int lastDot = paramName.lastIndexOf('.');
        if (lastDot >= 0 && lastDot < paramName.length() - 1) {
            String type = paramName.substring(lastDot + 1);

            // Collapse rf_d0/rf_d1/..., pwl_tt_0/pwl_tt_1/... and table_slope_0/... onto their prefix
            for (String prefix : INDEXED_TYPE_PREFIXES) {
                if (type.length() > prefix.length()
                        && type.startsWith(prefix)
                        && type.substring(prefix.length()).matches("\\d+")) {
                    return prefix;
                }
            }

            return type;
        }

        return null; // Could not determine type
    }

    /**
     * Generates an expression for the given parameter name using the counter value.
     *
     * @param paramName The parameter name
     * @param counterValue The counter value to replace # in the template
     * @return The generated expression (e.g., "lin_range(g(1), 10, 2000)")
     * @throws UnrecognizedParameterTypeException if the parameter type is not in the library
     */
    public static String generateExpression(String paramName, int counterValue)
            throws UnrecognizedParameterTypeException {
        String type = detectParameterType(paramName);

        if (type == null) {
            throw new UnrecognizedParameterTypeException(
                "Could not determine parameter type from name: " + paramName);
        }

        String template = TYPE_EXPRESSIONS.get(type);
        if (template == null) {
            throw new UnrecognizedParameterTypeException(
                "Parameter type not recognized: " + type);
        }

        return template.replace("#", String.valueOf(counterValue));
    }

    /**
     * Checks if a parameter type is recognized in the library.
     *
     * @param paramName The parameter name
     * @return true if the type is recognized, false otherwise
     */
    public static boolean isParameterTypeRecognized(String paramName) {
        String type = detectParameterType(paramName);
        return type != null && TYPE_EXPRESSIONS.containsKey(type);
    }

    /**
     * Exception thrown when a parameter type is not recognized.
     */
    public static class UnrecognizedParameterTypeException extends Exception {
        public UnrecognizedParameterTypeException(String message) {
            super(message);
        }
    }
}
