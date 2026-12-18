import {
    buttonSecondary,
    FieldError,
    inputClass,
    labelClass,
} from './ui';
import type {
    AttributeFilter,
    FillStyle,
    FilterOperator,
    FilterValue,
    HaloStyle,
    PointShape,
    StrokeStyle,
    StyleDefinition,
    StyleRule,
    Symbolizer,
} from '../types';

export function builtinDefinition(): StyleDefinition {
    return {
        rules: [
            {
                name: 'Built-in',
                min_scale: null,
                max_scale: null,
                filters: [],
                symbolizers: [
                    {
                        type: 'polygon',
                        fill: { color: '#4C9970', opacity: 170 / 255 },
                        stroke: { color: '#266044', opacity: 1, width: 1.5 },
                    },
                    {
                        type: 'line',
                        stroke: { color: '#205494', opacity: 1, width: 2 },
                    },
                    {
                        type: 'point',
                        size: 8,
                        shape: 'circle',
                        fill: { color: '#C4302B', opacity: 1 },
                        stroke: { color: '#781815', opacity: 1, width: 1 },
                    },
                ],
            },
        ],
    };
}

function defaultRule(): StyleRule {
    return {
        name: null,
        min_scale: null,
        max_scale: null,
        filters: [],
        symbolizers: [defaultSymbolizer('polygon')],
    };
}

function defaultSymbolizer(type: Symbolizer['type']): Symbolizer {
    switch (type) {
        case 'point':
            return {
                type: 'point',
                size: 8,
                shape: 'circle',
                fill: { color: '#C4302B', opacity: 1 },
                stroke: { color: '#781815', opacity: 1, width: 1 },
            };
        case 'line':
            return {
                type: 'line',
                stroke: { color: '#205494', opacity: 1, width: 2 },
            };
        case 'polygon':
            return {
                type: 'polygon',
                fill: { color: '#4C9970', opacity: 170 / 255 },
                stroke: { color: '#266044', opacity: 1, width: 1.5 },
            };
        case 'text':
            return {
                type: 'text',
                label: { type: 'property', property: '' },
                size: 12,
                fill: { color: '#1F2937', opacity: 1 },
                halo: { color: '#FFFFFF', opacity: 0.8, width: 1.5 },
            };
    }
}

export default function StyleEditor({
    definition,
    onChange,
    disabled = false,
}: {
    definition: StyleDefinition;
    onChange: (definition: StyleDefinition) => void;
    disabled?: boolean;
}) {
    function updateRule(index: number, update: (rule: StyleRule) => StyleRule) {
        onChange({
            ...definition,
            rules: definition.rules.map((rule, ruleIndex) => (ruleIndex === index ? update(rule) : rule)),
        });
    }

    function removeRule(index: number) {
        onChange({
            ...definition,
            rules: definition.rules.filter((_, ruleIndex) => ruleIndex !== index),
        });
    }

    function addRule() {
        onChange({ ...definition, rules: [...definition.rules, defaultRule()] });
    }

    return (
        <div className="space-y-4">
            {definition.rules.length === 0 && (
                <p className="rounded-lg border border-dashed border-zinc-300 p-4 text-sm text-zinc-500 dark:border-zinc-700 dark:text-zinc-400">
                    A style needs at least one rule.
                </p>
            )}

            {definition.rules.map((rule, ruleIndex) => (
                <RuleEditor
                    key={ruleIndex}
                    rule={rule}
                    disabled={disabled}
                    onChange={(next) => updateRule(ruleIndex, () => next)}
                    onRemove={() => removeRule(ruleIndex)}
                />
            ))}

            {!disabled && (
                <button type="button" onClick={addRule} className={buttonSecondary}>
                    Add rule
                </button>
            )}
        </div>
    );
}

function RuleEditor({
    rule,
    disabled,
    onChange,
    onRemove,
}: {
    rule: StyleRule;
    disabled: boolean;
    onChange: (rule: StyleRule) => void;
    onRemove: () => void;
}) {
    function updateFilter(index: number, update: (filter: AttributeFilter) => AttributeFilter) {
        onChange({
            ...rule,
            filters: rule.filters.map((filter, filterIndex) => (filterIndex === index ? update(filter) : filter)),
        });
    }

    function updateSymbolizer(index: number, next: Symbolizer) {
        onChange({
            ...rule,
            symbolizers: rule.symbolizers.map((symbolizer, symbolizerIndex) =>
                symbolizerIndex === index ? next : symbolizer,
            ),
        });
    }

    function removeSymbolizer(index: number) {
        onChange({
            ...rule,
            symbolizers: rule.symbolizers.filter((_, symbolizerIndex) => symbolizerIndex !== index),
        });
    }

    return (
        <div className="rounded-lg border border-zinc-200 p-4 dark:border-zinc-800">
            <div className="grid gap-4 sm:grid-cols-3">
                <div>
                    <label className={labelClass}>Rule name</label>
                    <input
                        className={`mt-1.5 ${inputClass}`}
                        value={rule.name ?? ''}
                        disabled={disabled}
                        placeholder="Optional"
                        onChange={(event) =>
                            onChange({ ...rule, name: event.target.value.trim() === '' ? null : event.target.value })
                        }
                    />
                </div>
                <div>
                    <label className={labelClass}>Minimum scale</label>
                    <input
                        type="number"
                        min={0}
                        step="any"
                        className={`mt-1.5 ${inputClass}`}
                        value={rule.min_scale ?? ''}
                        disabled={disabled}
                        placeholder="Any"
                        onChange={(event) => onChange({ ...rule, min_scale: optionalNumber(event.target.value) })}
                    />
                </div>
                <div>
                    <label className={labelClass}>Maximum scale</label>
                    <input
                        type="number"
                        min={0}
                        step="any"
                        className={`mt-1.5 ${inputClass}`}
                        value={rule.max_scale ?? ''}
                        disabled={disabled}
                        placeholder="Any"
                        onChange={(event) => onChange({ ...rule, max_scale: optionalNumber(event.target.value) })}
                    />
                </div>
            </div>

            <div className="mt-4">
                <div className="flex items-center justify-between">
                    <span className={labelClass}>Attribute filters (all must match)</span>
                    {!disabled && (
                        <button
                            type="button"
                            className="text-xs font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                            onClick={() =>
                                onChange({
                                    ...rule,
                                    filters: [...rule.filters, { property: '', operator: 'eq', value: '' }],
                                })
                            }
                        >
                            Add filter
                        </button>
                    )}
                </div>
                {rule.filters.length === 0 ? (
                    <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">Applies to every feature.</p>
                ) : (
                    <div className="mt-2 space-y-2">
                        {rule.filters.map((filter, filterIndex) => (
                            <FilterEditor
                                key={filterIndex}
                                filter={filter}
                                disabled={disabled}
                                onChange={(next) => updateFilter(filterIndex, () => next)}
                                onRemove={() =>
                                    onChange({
                                        ...rule,
                                        filters: rule.filters.filter((_, index) => index !== filterIndex),
                                    })
                                }
                            />
                        ))}
                    </div>
                )}
            </div>

            <div className="mt-4">
                <div className="flex items-center justify-between">
                    <span className={labelClass}>Symbolizers</span>
                    {!disabled && (
                        <div className="flex flex-wrap gap-1.5">
                            {(['point', 'line', 'polygon', 'text'] as const).map((type) => (
                                <button
                                    key={type}
                                    type="button"
                                    className="rounded-md border border-zinc-300 px-2 py-1 text-xs font-medium text-zinc-600 hover:bg-zinc-50 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                                    onClick={() =>
                                        onChange({
                                            ...rule,
                                            symbolizers: [...rule.symbolizers, defaultSymbolizer(type)],
                                        })
                                    }
                                >
                                    + {type}
                                </button>
                            ))}
                        </div>
                    )}
                </div>
                {rule.symbolizers.length === 0 && (
                    <p className="mt-1 text-xs text-red-600 dark:text-red-400">
                        A rule needs at least one symbolizer.
                    </p>
                )}
                <div className="mt-2 space-y-3">
                    {rule.symbolizers.map((symbolizer, symbolizerIndex) => (
                        <SymbolizerEditor
                            key={symbolizerIndex}
                            symbolizer={symbolizer}
                            disabled={disabled}
                            onChange={(next) => updateSymbolizer(symbolizerIndex, next)}
                            onRemove={() => removeSymbolizer(symbolizerIndex)}
                        />
                    ))}
                </div>
            </div>

            {!disabled && (
                <div className="mt-4 flex justify-end">
                    <button
                        type="button"
                        onClick={onRemove}
                        className="text-xs font-medium text-red-600 hover:text-red-500 dark:text-red-400"
                    >
                        Remove rule
                    </button>
                </div>
            )}
        </div>
    );
}

function FilterEditor({
    filter,
    disabled,
    onChange,
    onRemove,
}: {
    filter: AttributeFilter;
    disabled: boolean;
    onChange: (filter: AttributeFilter) => void;
    onRemove: () => void;
}) {
    function valueType(value: FilterValue): 'string' | 'number' | 'boolean' {
        return typeof value === 'number' ? 'number' : typeof value === 'boolean' ? 'boolean' : 'string';
    }

    function changeType(type: 'string' | 'number' | 'boolean') {
        const value = type === 'number' ? 0 : type === 'boolean' ? true : '';
        onChange({ ...filter, value });
    }

    return (
        <div className="grid gap-2 sm:grid-cols-[1.2fr_0.9fr_0.8fr_1fr_auto]">
            <input
                aria-label="Filter property"
                placeholder="property"
                className={inputClass}
                value={filter.property}
                disabled={disabled}
                onChange={(event) => onChange({ ...filter, property: event.target.value })}
            />
            <select
                aria-label="Filter operator"
                className={inputClass}
                value={filter.operator}
                disabled={disabled}
                onChange={(event) =>
                    onChange({ ...filter, operator: event.target.value as FilterOperator })
                }
            >
                {(['eq', 'ne', 'lt', 'lte', 'gt', 'gte'] as const).map((operator) => (
                    <option key={operator} value={operator}>
                        {operator}
                    </option>
                ))}
            </select>
            <select
                aria-label="Filter value type"
                className={inputClass}
                value={valueType(filter.value)}
                disabled={disabled}
                onChange={(event) => changeType(event.target.value as 'string' | 'number' | 'boolean')}
            >
                <option value="string">text</option>
                <option value="number">number</option>
                <option value="boolean">boolean</option>
            </select>
            {typeof filter.value === 'boolean' ? (
                <select
                    aria-label="Filter value"
                    className={inputClass}
                    value={String(filter.value)}
                    disabled={disabled}
                    onChange={(event) => onChange({ ...filter, value: event.target.value === 'true' })}
                >
                    <option value="true">true</option>
                    <option value="false">false</option>
                </select>
            ) : (
                <input
                    aria-label="Filter value"
                    className={inputClass}
                    type={typeof filter.value === 'number' ? 'number' : 'text'}
                    step={typeof filter.value === 'number' ? 'any' : undefined}
                    value={String(filter.value)}
                    disabled={disabled}
                    onChange={(event) => {
                        const raw = event.target.value;
                        if (typeof filter.value === 'number') {
                            const parsed = Number(raw);
                            onChange({ ...filter, value: Number.isFinite(parsed) ? parsed : 0 });
                        } else {
                            onChange({ ...filter, value: raw });
                        }
                    }}
                />
            )}
            {!disabled && (
                <button
                    type="button"
                    aria-label="Remove filter"
                    onClick={onRemove}
                    className="rounded-lg px-2 text-sm text-red-600 hover:bg-red-50 dark:text-red-400 dark:hover:bg-red-950/30"
                >
                    ✕
                </button>
            )}
        </div>
    );
}

function SymbolizerEditor({
    symbolizer,
    disabled,
    onChange,
    onRemove,
}: {
    symbolizer: Symbolizer;
    disabled: boolean;
    onChange: (symbolizer: Symbolizer) => void;
    onRemove: () => void;
}) {
    return (
        <div className="rounded-lg border border-zinc-200 bg-zinc-50/60 p-3 dark:border-zinc-800 dark:bg-zinc-950/40">
            <div className="mb-3 flex items-center justify-between">
                <span className="rounded-full bg-zinc-200 px-2 py-0.5 text-xs font-medium capitalize dark:bg-zinc-800">
                    {symbolizer.type}
                </span>
                {!disabled && (
                    <button
                        type="button"
                        className="text-xs font-medium text-red-600 hover:text-red-500 dark:text-red-400"
                        onClick={onRemove}
                    >
                        Remove
                    </button>
                )}
            </div>

            {symbolizer.type === 'point' && (
                <PointSymbolizerEditor symbolizer={symbolizer} disabled={disabled} onChange={onChange} />
            )}
            {symbolizer.type === 'line' && (
                <div>
                    <span className={labelClass}>Stroke</span>
                    <div className="mt-1.5">
                        <StrokeEditor
                            value={symbolizer.stroke}
                            disabled={disabled}
                            onChange={(stroke) => onChange({ ...symbolizer, stroke })}
                        />
                    </div>
                </div>
            )}
            {symbolizer.type === 'polygon' && (
                <div className="grid gap-4 sm:grid-cols-2">
                    <div>
                        <span className={labelClass}>Fill</span>
                        <div className="mt-1.5">
                            <OptionalFillEditor
                                value={symbolizer.fill}
                                disabled={disabled}
                                onChange={(fill) => onChange({ ...symbolizer, fill })}
                            />
                        </div>
                    </div>
                    <div>
                        <span className={labelClass}>Stroke</span>
                        <div className="mt-1.5">
                            <OptionalStrokeEditor
                                value={symbolizer.stroke}
                                disabled={disabled}
                                onChange={(stroke) => onChange({ ...symbolizer, stroke })}
                            />
                        </div>
                    </div>
                </div>
            )}
            {symbolizer.type === 'text' && (
                <div className="grid gap-4 sm:grid-cols-2">
                    <div>
                        <label className={labelClass}>Label source</label>
                        <div className="mt-1.5 grid gap-2">
                            <select
                                className={inputClass}
                                value={symbolizer.label.type}
                                disabled={disabled}
                                onChange={(event) => {
                                    const type = event.target.value as 'property' | 'literal';
                                    onChange({
                                        ...symbolizer,
                                        label:
                                            type === 'property'
                                                ? { type: 'property', property: '' }
                                                : { type: 'literal', text: '' },
                                    });
                                }}
                            >
                                <option value="property">Feature property</option>
                                <option value="literal">Literal text</option>
                            </select>
                            {symbolizer.label.type === 'property' ? (
                                <input
                                    aria-label="Label property"
                                    placeholder="property name"
                                    className={inputClass}
                                    value={symbolizer.label.property}
                                    disabled={disabled}
                                    onChange={(event) =>
                                        onChange({
                                            ...symbolizer,
                                            label: { type: 'property', property: event.target.value },
                                        })
                                    }
                                />
                            ) : (
                                <input
                                    aria-label="Label text"
                                    placeholder="Literal text"
                                    className={inputClass}
                                    value={symbolizer.label.text}
                                    disabled={disabled}
                                    onChange={(event) =>
                                        onChange({
                                            ...symbolizer,
                                            label: { type: 'literal', text: event.target.value },
                                        })
                                    }
                                />
                            )}
                            <div>
                                <label className={labelClass}>Size</label>
                                <input
                                    type="number"
                                    min={1}
                                    max={100}
                                    step="any"
                                    className={`mt-1.5 ${inputClass}`}
                                    value={symbolizer.size}
                                    disabled={disabled}
                                    onChange={(event) =>
                                        onChange({ ...symbolizer, size: numberOrZero(event.target.value) })
                                    }
                                />
                            </div>
                        </div>
                    </div>
                    <div>
                        <span className={labelClass}>Fill</span>
                        <div className="mt-1.5">
                            <FillEditor
                                value={symbolizer.fill}
                                disabled={disabled}
                                onChange={(fill) => onChange({ ...symbolizer, fill })}
                            />
                        </div>
                        <span className={`${labelClass} mt-3 block`}>Halo</span>
                        <div className="mt-1.5">
                            <OptionalHaloEditor
                                value={symbolizer.halo}
                                disabled={disabled}
                                onChange={(halo) => onChange({ ...symbolizer, halo })}
                            />
                        </div>
                    </div>
                </div>
            )}
        </div>
    );
}

function PointSymbolizerEditor({
    symbolizer,
    disabled,
    onChange,
}: {
    symbolizer: Extract<Symbolizer, { type: 'point' }>;
    disabled: boolean;
    onChange: (symbolizer: Symbolizer) => void;
}) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <div>
                <div className="grid grid-cols-2 gap-2">
                    <div>
                        <label className={labelClass}>Size</label>
                        <input
                            type="number"
                            min={1}
                            max={100}
                            step="any"
                            className={`mt-1.5 ${inputClass}`}
                            value={symbolizer.size}
                            disabled={disabled}
                            onChange={(event) => onChange({ ...symbolizer, size: numberOrZero(event.target.value) })}
                        />
                    </div>
                    <div>
                        <label className={labelClass}>Shape</label>
                        <select
                            className={`mt-1.5 ${inputClass}`}
                            value={symbolizer.shape}
                            disabled={disabled}
                            onChange={(event) =>
                                onChange({ ...symbolizer, shape: event.target.value as PointShape })
                            }
                        >
                            <option value="circle">circle</option>
                            <option value="square">square</option>
                            <option value="triangle">triangle</option>
                        </select>
                    </div>
                </div>
                <span className={`${labelClass} mt-3 block`}>Fill</span>
                <div className="mt-1.5">
                    <OptionalFillEditor
                        value={symbolizer.fill}
                        disabled={disabled}
                        onChange={(fill) => onChange({ ...symbolizer, fill })}
                    />
                </div>
            </div>
            <div>
                <span className={labelClass}>Stroke</span>
                <div className="mt-1.5">
                    <OptionalStrokeEditor
                        value={symbolizer.stroke}
                        disabled={disabled}
                        onChange={(stroke) => onChange({ ...symbolizer, stroke })}
                    />
                </div>
            </div>
        </div>
    );
}

function OptionalFillEditor({
    value,
    disabled,
    onChange,
}: {
    value: FillStyle | null;
    disabled: boolean;
    onChange: (value: FillStyle | null) => void;
}) {
    return (
        <div className="space-y-2">
            <label className="flex items-center gap-2 text-sm">
                <input
                    type="checkbox"
                    checked={value !== null}
                    disabled={disabled}
                    onChange={(event) =>
                        onChange(event.target.checked ? { color: '#4C9970', opacity: 1 } : null)
                    }
                />
                Enabled
            </label>
            {value !== null && <FillEditor value={value} disabled={disabled} onChange={onChange} />}
        </div>
    );
}

function OptionalStrokeEditor({
    value,
    disabled,
    onChange,
}: {
    value: StrokeStyle | null;
    disabled: boolean;
    onChange: (value: StrokeStyle | null) => void;
}) {
    return (
        <div className="space-y-2">
            <label className="flex items-center gap-2 text-sm">
                <input
                    type="checkbox"
                    checked={value !== null}
                    disabled={disabled}
                    onChange={(event) =>
                        onChange(event.target.checked ? { color: '#266044', opacity: 1, width: 1 } : null)
                    }
                />
                Enabled
            </label>
            {value !== null && <StrokeEditor value={value} disabled={disabled} onChange={onChange} />}
        </div>
    );
}

function OptionalHaloEditor({
    value,
    disabled,
    onChange,
}: {
    value: HaloStyle | null;
    disabled: boolean;
    onChange: (value: HaloStyle | null) => void;
}) {
    return (
        <div className="space-y-2">
            <label className="flex items-center gap-2 text-sm">
                <input
                    type="checkbox"
                    checked={value !== null}
                    disabled={disabled}
                    onChange={(event) =>
                        onChange(event.target.checked ? { color: '#FFFFFF', opacity: 1, width: 1.5 } : null)
                    }
                />
                Enabled
            </label>
            {value !== null && <HaloEditor value={value} disabled={disabled} onChange={onChange} />}
        </div>
    );
}

function FillEditor({
    value,
    disabled,
    onChange,
}: {
    value: FillStyle;
    disabled: boolean;
    onChange: (value: FillStyle) => void;
}) {
    return (
        <div className="grid grid-cols-2 gap-2">
            <ColorEditor
                value={value.color}
                disabled={disabled}
                onChange={(color) => onChange({ ...value, color })}
            />
            <div>
                <label className={labelClass}>Opacity</label>
                <input
                    type="number"
                    min={0}
                    max={1}
                    step="0.05"
                    className={`mt-1.5 ${inputClass}`}
                    value={value.opacity}
                    disabled={disabled}
                    onChange={(event) => onChange({ ...value, opacity: numberOrZero(event.target.value) })}
                />
            </div>
        </div>
    );
}

function StrokeEditor({
    value,
    disabled,
    onChange,
}: {
    value: StrokeStyle;
    disabled: boolean;
    onChange: (value: StrokeStyle) => void;
}) {
    return (
        <div className="grid grid-cols-3 gap-2">
            <ColorEditor
                value={value.color}
                disabled={disabled}
                onChange={(color) => onChange({ ...value, color })}
            />
            <div>
                <label className={labelClass}>Opacity</label>
                <input
                    type="number"
                    min={0}
                    max={1}
                    step="0.05"
                    className={`mt-1.5 ${inputClass}`}
                    value={value.opacity}
                    disabled={disabled}
                    onChange={(event) => onChange({ ...value, opacity: numberOrZero(event.target.value) })}
                />
            </div>
            <div>
                <label className={labelClass}>Width</label>
                <input
                    type="number"
                    min={0}
                    max={100}
                    step="any"
                    className={`mt-1.5 ${inputClass}`}
                    value={value.width}
                    disabled={disabled}
                    onChange={(event) => onChange({ ...value, width: numberOrZero(event.target.value) })}
                />
            </div>
        </div>
    );
}

function HaloEditor({
    value,
    disabled,
    onChange,
}: {
    value: HaloStyle;
    disabled: boolean;
    onChange: (value: HaloStyle) => void;
}) {
    return <StrokeEditor value={value} disabled={disabled} onChange={onChange} />;
}

function ColorEditor({
    value,
    disabled,
    onChange,
}: {
    value: string;
    disabled: boolean;
    onChange: (value: string) => void;
}) {
    return (
        <div>
            <label className={labelClass}>Color</label>
            <div className="mt-1.5 flex items-center gap-1.5">
                <span
                    aria-hidden="true"
                    className="h-9 w-6 shrink-0 rounded border border-zinc-300 dark:border-zinc-700"
                    style={{ backgroundColor: value }}
                />
                <input
                    className={inputClass}
                    value={value}
                    disabled={disabled}
                    placeholder="#RRGGBB"
                    onChange={(event) => onChange(event.target.value)}
                />
            </div>
        </div>
    );
}

export function StyleValidationHint() {
    return (
        <FieldError message="Unsupported properties and invalid values are rejected when the style is saved." />
    );
}

function numberOrZero(value: string): number {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : 0;
}

function optionalNumber(value: string): number | null {
    if (value.trim() === '') {
        return null;
    }
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : null;
}
