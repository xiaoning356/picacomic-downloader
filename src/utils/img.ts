import { convertFileSrc } from '@tauri-apps/api/core'
import { Image, ImageRespData } from '../bindings.ts'

export function convertToProxyImgUrl(url: string, revision = 0): string {
  if (!url.startsWith('http://') && !url.startsWith('https://')) {
    return url
  }

  const proxiedUrl = convertFileSrc(url, 'pica-img')
  return revision > 0 ? `${proxiedUrl}?r=${revision}` : proxiedUrl
}

export function getPicaImgUrl(img: Image | ImageRespData, revision = 0): string {
  if (img.fileServer === '' || img.path === '') {
    return ''
  }

  return convertToProxyImgUrl(`${img.fileServer}/static/${img.path}`, revision)
}
