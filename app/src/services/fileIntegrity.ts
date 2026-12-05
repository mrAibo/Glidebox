import { invoke } from '@tauri-apps/api/core';
import type { TelegramFile } from '../types';
import { getCurrentAccountId } from './currentAccount';
import { sourceFolder } from './fileIdentity';

/**
 * `unknown` means no checksum was recorded for the file: another device
 * uploaded it, or an earlier version did. It is not a failed check.
 */
export type IntegrityStatus = 'match' | 'mismatch' | 'unknown';

/**
 * Streams the file from Telegram without saving it and compares it with the
 * checksum recorded when it was uploaded; protected files are checked by
 * their own envelope.
 */
export async function verifyFileIntegrity(
    file: Pick<TelegramFile, 'id' | 'folder_id'>,
    activeFolderId: number | null,
): Promise<IntegrityStatus> {
    const report = await invoke<{ status: IntegrityStatus }>('cmd_verify_file_integrity', {
        req: {
            owner_id: await getCurrentAccountId(),
            message_id: file.id,
            folder_id: sourceFolder(file, activeFolderId),
            transfer_id: `verify-${crypto.randomUUID()}`,
            prompt_token: null,
        },
    });
    return report.status;
}
