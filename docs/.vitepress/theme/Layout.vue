<script setup lang="ts">
import DefaultTheme from 'vitepress/theme'
import { useData } from 'vitepress'
import AuthPanel from './components/AuthPanel.vue'
import InstallCommand from './components/InstallCommand.vue'

const { Layout } = DefaultTheme
const { page } = useData()
</script>

<template>
  <Layout>
    <template #home-hero-info-before>
      <p class="eguard-eyebrow">
        <span class="eguard-eyebrow__dot" aria-hidden="true" />
        Polkit session agent
        <span class="eguard-eyebrow__sep" aria-hidden="true">/</span>
        Rust + egui
      </p>
    </template>

    <template #home-hero-image>
      <AuthPanel />
    </template>

    <template #home-hero-actions-after>
      <InstallCommand />
    </template>

    <template #home-features-before>
      <div class="eguard-section-label">
        <span>Why eguard</span>
        <span class="eguard-section-label__line" aria-hidden="true" />
      </div>
    </template>

    <template #doc-before>
      <p class="eguard-doc-eyebrow">
        <span class="eguard-doc-eyebrow__mark" aria-hidden="true" />
        eguard / {{ page.title || 'guide' }}
      </p>
    </template>
  </Layout>
</template>
