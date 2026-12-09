#!/bin/bash
# machine 1: SageMath from conda-forge in ~/authors-script/mm, and the authors' repository
set -eux
mkdir -p ~/authors-script && cd ~/authors-script
[ -x bin/micromamba ] || curl -sSL https://micro.mamba.pm/api/micromamba/linux-64/latest | tar -xj bin/micromamba
export MAMBA_ROOT_PREFIX=~/authors-script/mm
[ -x mm/envs/sage/bin/sage ] || ./bin/micromamba create -y -q -n sage -c conda-forge sage python=3.12
[ -d hadeshash ] || git clone -q https://extgit.isec.tugraz.at/krypto/hadeshash.git hadeshash || git clone -q https://extgit.iaik.tugraz.at/krypto/hadeshash.git hadeshash
cd hadeshash && git log -1 --format='%H %ad %s' && ls -la code
cd .. && mm/envs/sage/bin/sage --version
