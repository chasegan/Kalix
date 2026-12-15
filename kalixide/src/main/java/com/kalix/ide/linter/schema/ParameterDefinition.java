package com.kalix.ide.linter.schema;

/**
 * Defines a parameter within a node type including its type, constraints, and validation rules.
 */
public class ParameterDefinition {
    public String name;
    public String type;
    public String description;
    public Integer count; // For number_sequence type
    public Double min;    // For number/integer types
    public Double max;    // For number/integer types
    /** For number types: the engine refuses {@code nan} here. */
    public boolean notNan;
    /** For number types: the engine refuses {@code nan} and infinity here. */
    public boolean finite;
    public String pattern; // For custom validation
    /** {@link #pattern} compiled once at schema load; null if absent or invalid. */
    public java.util.regex.Pattern compiledPattern;
    /** A comma-separated table the engine reads with {@code split_list}: no empty part. */
    public boolean list;
}