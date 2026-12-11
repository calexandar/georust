export function formatDate(value: string | null | undefined): string {
    if (!value) {
        return '—';
    }

    return new Date(value).toLocaleString(undefined, {
        dateStyle: 'medium',
        timeStyle: 'short',
    });
}

export function isExpired(value: string | null): boolean {
    return value !== null && new Date(value).getTime() <= Date.now();
}
