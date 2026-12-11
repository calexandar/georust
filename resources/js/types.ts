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

export const ROLES: Role[] = ['owner', 'admin', 'member'];
