import { normalizeRpcError, type SearchQueryResult } from '@/rpc';
import { searchGuard } from './shared';
import type { AppState, SliceCreator } from './types';

export const createSearchSlice: SliceCreator<Pick<
  AppState,
  'runSearch' | 'renameTag' | 'loadTagBlocks' | 'loadSavedSearches' | 'saveSearch' | 'deleteSavedSearch'
>> = (set, get) => ({
  runSearch: async (query, semantic, opts) => {
      const { client, searchSemantic } = get();
      if (!client) return;
      // Every call, a cleared query included, supersedes the queries still on their way.
      const ticket = searchGuard.begin();
      const nextSemantic = semantic ?? searchSemantic;
      set({ searchQuery: query, searchSemantic: nextSemantic });
      if (query.trim().length === 0) {
        set({
          searchResults: [],
          searchExplain: null,
          searchError: null,
          searchAttachmentsPending: 0,
        });
        return;
      }
      let res: SearchQueryResult;
      try {
        res = await client.call('search.query', {
          query,
          semantic: nextSemantic,
          ...(opts?.caseSensitive !== undefined ? { caseSensitive: opts.caseSensitive } : {}),
          ...(opts?.regex !== undefined ? { regex: opts.regex } : {}),
          ...(opts?.sort ? { sort: opts.sort } : {}),
        });
      } catch (error) {
        if (!ticket.isCurrent()) return;
        const rpcErr = normalizeRpcError(error);
        set({
          searchResults: [],
          searchExplain: null,
          searchAttachmentsPending: 0,
          searchError: rpcErr.message,
        });
        if (rpcErr.code === 'invalid_params') return;
        throw error;
      }
      if (!ticket.isCurrent()) return;
      set({
        searchResults: res.results,
        searchExplain: res.explain ?? null,
        searchError: null,
        searchAttachmentsPending: res.attachmentsPending ?? 0,
      });
    },

  renameTag: async (oldTag, newTag) => {
      const { client } = get();
      if (!client) return null;
      try {
        const res = await client.call('tags.rename', { oldTag, newTag });
        set({ tags: res.tags });
        await get().refreshCoreData();
        return res;
      } catch {
        return null;
      }
    },

  loadTagBlocks: async (tag, limit = 50, offset = 0) => {
      const { client } = get();
      if (!client) return { items: [], total: 0 };
      const res = await client.call('tags.blocks', { tag, limit, offset });
      return {
        items: res.items,
        total: typeof res.total === 'number' ? res.total : res.items.length,
      };
    },

  loadSavedSearches: async () => {
      const { client } = get();
      if (!client) return [];
      try {
        const res = await client.call('search.savedList', {});
        set({ savedSearches: res.items });
        return res.items;
      } catch {
        return [];
      }
    },

  saveSearch: async (params) => {
      const { client } = get();
      if (!client) return [];
      try {
        const res = await client.call('search.save', params);
        set({ savedSearches: res.items });
        return res.items;
      } catch {
        return [];
      }
    },

  deleteSavedSearch: async (id) => {
      const { client } = get();
      if (!client) return [];
      try {
        const res = await client.call('search.delete', { id });
        set({ savedSearches: res.items });
        return res.items;
      } catch {
        return [];
      }
    },
});
