export interface User {
    id: number;
    name: string;
    email: string;
    email_verified_at: string | null;
    created_at: string;
    updated_at: string;
}

export type Role = 'owner' | 'admin' | 'member';

export interface Organization {
    id: number;
    name: string;
    slug: string;
    settings: Record<string, unknown>;
    created_at: string;
    updated_at: string;
}

export interface OrganizationMember {
    id: number;
    organization_id: number;
    user_id: number;
    role: Role;
    created_at: string;
    updated_at: string;
    organization?: Organization;
    user?: User;
}

export interface Workspace {
    id: number;
    organization_id: number;
    name: string;
    slug: string;
    description: string | null;
    created_at: string;
    updated_at: string;
}

export interface ApiToken {
    id: number;
    organization_id: number;
    user_id: number;
    name: string;
    scopes: string[];
    last_used_at: string | null;
    expires_at: string | null;
    revoked_at: string | null;
    created_at: string;
    updated_at: string;
}

export interface AuditLog {
    id: number;
    organization_id: number | null;
    actor_user_id: number | null;
    action: string;
    resource_type: string;
    resource_id: string | null;
    details: Record<string, unknown>;
    ip_address: string | null;
    created_at: string;
    updated_at: string;
    actor?: User | null;
}

export interface SharedProps {
    [key: string]: unknown;
    name: string;
    status: string | null;
    auth: {
        user: User | null;
    };
}

export type DatastoreKind = 'postgis' | 'file';
export type DatasetKind = 'vector' | 'raster';
export type ImportStatus = 'pending' | 'running' | 'succeeded' | 'failed' | 'cancelled';

export interface Datastore {
    id: number;
    organization_id: number;
    name: string;
    kind: DatastoreKind;
    file_path: string | null;
    file_name: string | null;
    file_format: string | null;
    last_tested_at: string | null;
    last_error: string | null;
    created_at: string;
    updated_at: string;
}

export interface DatasetAttribute {
    name: string;
    field_type: string;
    nullable: boolean | null;
}

export interface DatasetSource {
    type: 'postgis' | 'file';
    schema?: string;
    table?: string;
    geometry_column?: string;
    layer?: string | null;
}

export interface RasterBandInfo {
    index: number;
    data_type: string;
    nodata: number | null;
}

export interface RasterInfo {
    width: number;
    height: number;
    bands: RasterBandInfo[];
}

export interface Dataset {
    id: number;
    datastore_id: number;
    name: string;
    kind: DatasetKind;
    source: DatasetSource;
    geometry_type: string | null;
    feature_count: number | null;
    srid: number | null;
    crs_wkt: string | null;
    extent: [number, number, number, number] | null;
    attributes: DatasetAttribute[];
    raster: RasterInfo | null;
    created_at: string;
    updated_at: string;
}

export interface Import {
    id: number;
    dataset_id: number;
    target_datastore_id: number;
    status: ImportStatus;
    target_schema: string;
    target_table: string;
    progress: number;
    error: string | null;
    started_at: string | null;
    finished_at: string | null;
    created_at: string;
    updated_at: string;
}

export interface LayerConfiguration {
    name: string;
    title: string;
    abstract_text: string | null;
    keywords: string[];
    attribution: string | null;
    bounds: [number, number, number, number] | null;
    native_srid: number | null;
    output_srids: number[];
    exposed_attributes: string[];
    default_limit: number;
    max_limit: number;
    default_style: string | null;
}

export interface Layer extends LayerConfiguration {
    id: number;
    public_id: string;
    organization_id: number;
    dataset_id: number;
    enabled: boolean;
    published_at: string | null;
    created_at: string;
    updated_at: string;
}

export interface LayerVersion {
    id: number;
    layer_id: number;
    version: number;
    configuration: LayerConfiguration;
    created_by_user_id: number | null;
    created_at: string;
    updated_at: string;
}

export const ROLES: Role[] = ['owner', 'admin', 'member'];
