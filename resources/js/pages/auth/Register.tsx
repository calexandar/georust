import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { buttonPrimary, FieldError, inputClass, labelClass } from '../../components/ui';

export default function Register() {
    const { data, setData, post, processing, errors } = useForm({
        name: '',
        email: '',
        password: '',
        password_confirmation: '',
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        post('/register');
    }

    return (
        <>
            <Head title="Create account — GeoRust" />

            <div className="flex min-h-screen items-center justify-center bg-zinc-50 px-4 py-12 dark:bg-zinc-950">
                <div className="w-full max-w-sm">
                    <div className="mb-8 text-center">
                        <Link
                            href="/welcome"
                            className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100"
                        >
                            GeoRust
                        </Link>
                        <p className="mt-2 text-sm text-zinc-500 dark:text-zinc-400">
                            Create your account and a personal organization.
                        </p>
                    </div>

                    <form
                        onSubmit={submit}
                        className="space-y-5 rounded-xl border border-zinc-200 bg-white p-6 shadow-sm dark:border-zinc-800 dark:bg-zinc-900"
                    >
                        <div>
                            <label htmlFor="name" className={labelClass}>
                                Name
                            </label>
                            <input
                                id="name"
                                type="text"
                                autoComplete="name"
                                required
                                value={data.name}
                                onChange={(event) => setData('name', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={errors.name} />
                        </div>

                        <div>
                            <label htmlFor="email" className={labelClass}>
                                Email
                            </label>
                            <input
                                id="email"
                                type="email"
                                autoComplete="email"
                                required
                                value={data.email}
                                onChange={(event) => setData('email', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={errors.email} />
                        </div>

                        <div>
                            <label htmlFor="password" className={labelClass}>
                                Password
                            </label>
                            <input
                                id="password"
                                type="password"
                                autoComplete="new-password"
                                required
                                value={data.password}
                                onChange={(event) => setData('password', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                            <FieldError message={errors.password} />
                        </div>

                        <div>
                            <label htmlFor="password_confirmation" className={labelClass}>
                                Confirm password
                            </label>
                            <input
                                id="password_confirmation"
                                type="password"
                                autoComplete="new-password"
                                required
                                value={data.password_confirmation}
                                onChange={(event) => setData('password_confirmation', event.target.value)}
                                className={`mt-1.5 ${inputClass}`}
                            />
                        </div>

                        <button type="submit" disabled={processing} className={`w-full ${buttonPrimary}`}>
                            {processing ? 'Creating account…' : 'Create account'}
                        </button>

                        <p className="text-center text-sm text-zinc-500 dark:text-zinc-400">
                            Already registered?{' '}
                            <Link
                                href="/login"
                                className="font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                            >
                                Sign in
                            </Link>
                        </p>
                    </form>
                </div>
            </div>
        </>
    );
}
