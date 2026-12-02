<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    subtitle: string;
    icon: Snippet;
    action?: Snippet;
  }

  let { title, subtitle, icon, action }: Props = $props();
</script>

<div class="empty-stage">
  <div class="empty-medallion" aria-hidden="true">
    {@render icon()}
  </div>
  <h2>{title}</h2>
  <p>{subtitle}</p>
  {#if action}
    <div class="empty-cta">
      {@render action()}
    </div>
  {/if}
</div>

<style>
  .empty-stage {
    flex: 1;
    min-height: 320px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: var(--space-8) var(--space-5);
    gap: 10px;
  }

  .empty-medallion {
    width: 56px;
    height: 56px;
    border-radius: 18px;
    background: var(--surface-elevated);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    margin-bottom: 6px;
  }

  h2 {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }

  p {
    margin: 0;
    max-width: 340px;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: var(--leading-normal);
  }

  .empty-cta {
    margin-top: 10px;
  }
</style>
